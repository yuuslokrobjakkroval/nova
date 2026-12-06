// Browser mode: REST + server-sent events against scaler-server (apps/server/src),
// and resumable chunked uploads.

import { toast } from "sonner";

import { basename, size } from "./format";
import { useStore } from "./store";
import type { Check, JobSpec, JobView } from "./types";

export class ApiError extends Error {
  status: number;
  data: Record<string, unknown>;
  constructor(message: string, status: number, data: Record<string, unknown> = {}) {
    super(message);
    this.status = status;
    this.data = data;
  }
}

async function api<T>(path: string, init: RequestInit & { json?: unknown } = {}): Promise<T> {
  const { json, ...rest } = init;
  const req: RequestInit = { ...rest, headers: { ...(rest.headers as Record<string, string>) } };
  if (json !== undefined) {
    req.method ??= "POST";
    (req.headers as Record<string, string>)["Content-Type"] = "application/json";
    req.body = JSON.stringify(json);
  }
  const r = await fetch(path, req);
  const data = await r.json().catch(() => ({}));
  if (r.status === 401 && path !== "/api/login") useStore.setState({ authed: false });
  if (!r.ok) throw new ApiError((data as { error?: string }).error || `${r.status} ${r.statusText}`, r.status, data);
  return data as T;
}

export interface ServerStatus {
  version: string;
  checks: Check[];
  busy: boolean;
  max_upload: number;
  chunk_size: number;
}

export const web = {
  status: () => api<ServerStatus>("/api/status"),
  login: (token: string) => api<{ ok: boolean }>("/api/login", { json: { token } }),
  logout: () => api<{ ok: boolean }>("/api/logout", { method: "POST" }),
  listJobs: () => api<JobView[]>("/api/jobs"),
  cancelJob: (id: number) => api("/api/jobs/" + id + "/cancel", { method: "POST" }),
  retryJob: (id: number, spec: JobSpec) => api<JobView>(`/api/jobs/${id}/retry`, { json: spec }),
  deleteJob: (id: number) => api(`/api/jobs/${id}`, { method: "DELETE" }),
  fileUrl: (id: number, path: string, inline = false) => `/api/jobs/${id}/files/${encodeURIComponent(basename(path))}${inline ? "?inline=1" : ""}`,
};

// ---- live events ------------------------------------------------------------------

type ServerEvent =
  | { type: "job"; job: JobView }
  | { type: "progress"; id: number; stage: string; progress: number }
  | { type: "removed"; id: number }
  | { type: "resync" };

export async function loadJobs() {
  const list = await web.listJobs();
  useStore.setState({ jobs: Object.fromEntries(list.map((j) => [j.id, j])) });
}

let events: EventSource | null = null;

export function connectEvents() {
  events?.close();
  const es = new EventSource("/api/events");
  events = es;
  es.onopen = () => {
    useStore.setState({ live: true });
    loadJobs().catch(() => {});
  };
  es.onerror = () => useStore.setState({ live: false }); // EventSource reconnects by itself
  es.onmessage = (e) => {
    const m = JSON.parse(e.data) as ServerEvent;
    const st = useStore.getState();
    if (m.type === "job") st.upsertJob(m.job);
    else if (m.type === "progress") st.progress(m.id, m.stage, m.progress);
    else if (m.type === "removed") st.forgetJob(m.id);
    else if (m.type === "resync") loadJobs().catch(() => {});
  };
}

export function disconnectEvents() {
  events?.close();
  events = null;
}

// ---- uploads ----------------------------------------------------------------------

export type UploadState = "waiting" | "uploading" | "retrying" | "finishing" | "failed" | "cancelled";

/** What the UI shows. The File and the request live in `live` below. */
export interface UploadView {
  key: string;
  name: string;
  size: number;
  sent: number;
  speed: number; // bytes per second
  state: UploadState;
  error: string | null;
  cursor: boolean;
}

interface LiveUpload {
  file: File;
  cursor: unknown | null;
  id: string | null;
  xhr: XMLHttpRequest | null;
}

const live = new Map<string, LiveUpload>();
let pumping = false;

const RESUME_KEY = "scaler.web.uploads"; // file fingerprint -> upload id, to resume after a reload
const resumable = (): Record<string, string> => {
  try {
    return JSON.parse(localStorage.getItem(RESUME_KEY) || "{}");
  } catch {
    return {};
  }
};
const fingerprint = (f: File) => `${f.name}|${f.size}|${f.lastModified}`;
function remember(f: File, id: string | null) {
  const r = resumable();
  if (id) r[fingerprint(f)] = id;
  else delete r[fingerprint(f)];
  localStorage.setItem(RESUME_KEY, JSON.stringify(r));
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

function patch(key: string, p: Partial<UploadView>) {
  useStore.setState((s) => ({ uploads: s.uploads.map((u) => (u.key === key ? { ...u, ...p } : u)) }));
}
const view = (key: string) => useStore.getState().uploads.find((u) => u.key === key);

export const VIDEO_RE = /\.(mkv|mp4|mov|flv|ts)$/i;

/** Queue files for upload. A `<name>.cursor.json` from the tracker rides along with its recording. */
export async function addFiles(list: FileList | File[]) {
  const files = Array.from(list);
  const st = useStore.getState();
  const cursors = new Map<string, unknown>();
  for (const f of files.filter((f) => f.name.toLowerCase().endsWith(".cursor.json"))) {
    try {
      cursors.set(f.name.slice(0, -".cursor.json".length).toLowerCase(), JSON.parse(await f.text()));
    } catch {
      toast.error(`${f.name} is not a valid cursor log`);
    }
  }
  const videos = files.filter((f) => VIDEO_RE.test(f.name));
  if (!videos.length) {
    toast.error(cursors.size ? "Add the recording together with its .cursor.json." : "Those are not recordings (mkv, mp4, mov).");
    return;
  }
  if (!st.settings.presets.length) return void toast.error("Choose at least one platform first.");
  const added: UploadView[] = [];
  for (const f of videos) {
    if (st.maxUpload && f.size > st.maxUpload) {
      toast.error(`${f.name} is larger than the server accepts (${size(st.maxUpload)}).`);
      continue;
    }
    const key = Math.random().toString(36).slice(2);
    const cursor = cursors.get(f.name.replace(/\.[^.]+$/, "").toLowerCase()) ?? null;
    live.set(key, { file: f, cursor, id: null, xhr: null });
    added.push({ key, name: f.name, size: f.size, sent: 0, speed: 0, state: "waiting", error: null, cursor: cursor !== null });
  }
  useStore.setState((s) => ({ uploads: [...s.uploads, ...added] }));
  void pump();
}

/** One piece, with progress (fetch cannot report upload progress). */
function putChunk(u: LiveUpload, offset: number, blob: Blob, onProgress: (loaded: number) => void) {
  return new Promise<{ received: number }>((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    u.xhr = xhr;
    xhr.open("PUT", `/api/uploads/${u.id}?offset=${offset}`);
    xhr.setRequestHeader("Content-Type", "application/octet-stream");
    xhr.upload.onprogress = (e) => onProgress(e.loaded);
    xhr.onload = () => {
      let data: Record<string, unknown> = {};
      try {
        data = JSON.parse(xhr.responseText);
      } catch {
        /* not JSON */
      }
      if (xhr.status === 401) useStore.setState({ authed: false });
      if (xhr.status >= 200 && xhr.status < 300) resolve(data as { received: number });
      else reject(new ApiError((data.error as string) || `HTTP ${xhr.status}`, xhr.status, data));
    };
    xhr.onerror = () => reject(new ApiError("network error", 0));
    xhr.onabort = () => reject(new ApiError("cancelled", -1));
    xhr.send(blob);
  });
}

async function run(key: string) {
  const u = live.get(key)!;
  const f = u.file;
  patch(key, { state: "uploading", error: null });
  let sent = 0;
  let chunk = 8 * 1024 * 1024;
  // Resume an upload of the same file started before a reload, if the server still has it.
  const prev = resumable()[fingerprint(f)];
  if (prev && !u.id) {
    try {
      const st = await api<{ received: number; chunk_size: number }>(`/api/uploads/${prev}`);
      u.id = prev;
      sent = st.received;
      chunk = st.chunk_size;
    } catch {
      remember(f, null);
    }
  } else if (u.id) {
    sent = (await api<{ received: number }>(`/api/uploads/${u.id}`)).received;
  }
  if (!u.id) {
    const st = await api<{ id: string; chunk_size: number }>("/api/uploads", { json: { name: f.name, size: f.size } });
    u.id = st.id;
    chunk = st.chunk_size;
    remember(f, u.id);
  }
  patch(key, { sent });

  let failures = 0;
  let t0 = performance.now();
  let base = sent;
  while (sent < f.size) {
    if (view(key)?.state === "cancelled") return;
    const end = Math.min(sent + chunk, f.size);
    try {
      const r = await putChunk(u, sent, f.slice(sent, end), (loaded) => {
        const done = sent + loaded;
        patch(key, { sent: done, speed: (done - base) / Math.max(0.5, (performance.now() - t0) / 1000) });
      });
      sent = r.received;
      failures = 0;
    } catch (e) {
      if (view(key)?.state === "cancelled") return;
      const err = e as ApiError;
      if (err.status === 409 && typeof err.data.received === "number") {
        sent = err.data.received;
        continue;
      }
      if (err.status === 404) {
        remember(f, null);
        u.id = null;
        throw new Error("The server forgot this upload; add the file again.");
      }
      if (err.status >= 400 && err.status < 500) throw err;
      // Network trouble or a server hiccup: wait, ask where we are, carry on.
      failures++;
      patch(key, { state: "retrying", error: `${err.message}; retrying…` });
      await sleep(Math.min(30000, 1000 * 2 ** Math.min(failures, 5)));
      try {
        sent = (await api<{ received: number }>(`/api/uploads/${u.id}`)).received;
      } catch {
        /* still offline */
      }
      if (view(key)?.state === "cancelled") return;
      patch(key, { state: "uploading", error: null, sent });
      t0 = performance.now();
      base = sent;
    }
  }
  patch(key, { state: "finishing", sent: f.size });
  const job = await api<JobView>(`/api/uploads/${u.id}/finish`, { json: { spec: useStore.getState().spec(), cursor_log: u.cursor } });
  remember(f, null);
  useStore.getState().upsertJob(job);
  live.delete(key);
  useStore.setState((s) => ({ uploads: s.uploads.filter((x) => x.key !== key) }));
}

async function pump() {
  if (pumping) return;
  pumping = true;
  try {
    for (let u; (u = useStore.getState().uploads.find((x) => x.state === "waiting")); ) {
      try {
        await run(u.key);
      } catch (e) {
        if (view(u.key)?.state !== "cancelled") patch(u.key, { state: "failed", error: (e as Error).message });
      }
    }
  } finally {
    pumping = false;
  }
}

export function cancelUpload(key: string) {
  const u = live.get(key);
  patch(key, { state: "cancelled", error: null, speed: 0 });
  if (!u) return;
  u.xhr?.abort();
  if (u.id) {
    api(`/api/uploads/${u.id}`, { method: "DELETE" }).catch(() => {});
    remember(u.file, null);
    u.id = null;
  }
  patch(key, { sent: 0 });
}

export function retryUpload(key: string) {
  patch(key, { state: "waiting", error: null });
  void pump();
}

export function removeUpload(key: string) {
  live.delete(key);
  useStore.setState((s) => ({ uploads: s.uploads.filter((x) => x.key !== key) }));
}

export const uploadsBusy = () => useStore.getState().uploads.some((u) => u.state === "uploading" || u.state === "retrying" || u.state === "finishing");

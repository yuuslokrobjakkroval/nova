// Every call into the Rust side (apps/desktop/src/main.rs) goes through here.

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import type { Area, RecEvent } from "./recorder";
import type { ReplayEvent } from "./replay";
import type { Check, JobSpec, JobView, Monitor, TrackerEvent, WatchStatus } from "./types";

export const backend = {
  doctor: () => invoke<Check[]>("doctor"),
  dataDir: () => invoke<string>("data_dir"),
  /** Whether auto clips can ask Claude: the key comes from ANTHROPIC_API_KEY, was saved here, or is missing. */
  clipKeyStatus: () => invoke<"env" | "saved" | "none">("clip_key_status"),
  clipKeySet: (key: string | null) => invoke<void>("clip_key_set", { key }),

  addFiles: (paths: string[], spec: JobSpec) => invoke<{ added: JobView[]; ignored: string[] }>("add_files", { paths, spec }),
  listJobs: () => invoke<JobView[]>("list_jobs"),
  cancelJob: (id: number) => invoke<void>("cancel_job", { id }),
  retryJob: (id: number, spec: JobSpec | null) => invoke<void>("retry_job", { id, spec }),
  removeJobs: (id: number | null) => invoke<void>("remove_jobs", { id }),

  pickFiles: () => invoke<string[]>("pick_files"),
  pickFolder: (title: string) => invoke<string | null>("pick_folder", { title }),
  reveal: (path: string) => invoke<void>("reveal", { path }),
  openPath: (path: string) => invoke<void>("open_path", { path }),

  monitors: () => invoke<Monitor[]>("monitors"),
  trackerStart: (url: string, password: string | null, monitor: number | null) => invoke<void>("tracker_start", { url, password, monitor }),
  trackerStop: () => invoke<void>("tracker_stop"),
  trackerStatus: () => invoke<{ running: boolean; last: TrackerEvent | null }>("tracker_status"),

  watchStart: (folder: string, spec: JobSpec) => invoke<WatchStatus>("watch_start", { folder, spec }),
  watchStop: () => invoke<void>("watch_stop"),
  watchSetSpec: (spec: JobSpec) => invoke<void>("watch_set_spec", { spec }),
  watchStatus: () => invoke<WatchStatus>("watch_status"),

  quit: () => invoke<void>("quit"),
};

export interface Events {
  job: JobView;
  "job-progress": { id: number; stage: string; progress: number };
  tracker: TrackerEvent;
  watch: WatchStatus;
  "drop-hover": boolean;
  "files-dropped": string[];
  "confirm-close": null;
  rec: RecEvent;
  "rec-hotkey": null;
  "region-picked": Area | null;
  /** A recording made from the launch bar was saved: the main window opens it. */
  "bar-take": string;
  "editor-proxy": number;
  replay: ReplayEvent;
}

export function on<K extends keyof Events>(name: K, handler: (payload: Events[K]) => void): Promise<UnlistenFn> {
  return listen<Events[K]>(name, (e) => handler(e.payload));
}

export function errorText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}

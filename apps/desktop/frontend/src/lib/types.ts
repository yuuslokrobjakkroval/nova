// Mirrors of the Rust types the backend sends (scaler-core job.rs / queue.rs / doctor.rs,
// scaler-capture tracker.rs). Field names are the serde names.

import type { Edit } from "./editor";

export type Platform = "tiktok" | "youtube" | "discord";
export type JobState = "queued" | "running" | "done" | "skipped" | "failed" | "cancelled";
export type ReframeMode = "auto" | "fit" | "crop";

export interface Facts {
  width: number;
  height: number;
  fps: number;
  duration_s: number;
  cursor_log: boolean;
  tips: string[];
}

export interface Summary {
  width: number;
  height: number;
  fps: number;
  duration_s: number;
  output_duration_s: number;
  encoder: string;
  reframe: string; // "auto-zoom" | "fit" | "crop"
  parts: number;
  chapters: number;
  captions: boolean;
  clips?: number;
}

export interface OutputFile {
  path: string;
  bytes: number;
  width: number;
  height: number;
  duration_s: number;
}

export interface Output {
  platform: Platform;
  files: OutputFile[];
  elapsed: { secs: number; nanos: number };
}

export interface Report {
  input: string;
  summary: Summary;
  outputs: Output[];
  failed: { platform: Platform; error: string }[];
  captions_file: string | null;
  chapters_file: string | null;
  chapters: string | null;
  /** Times are in the full-length exports; `clip_output` has their files in the same order. */
  clips?: Clip[];
  clip_output?: Output | null;
}

/** scaler-core clips.rs */
export interface Clip {
  start: number;
  end: number;
  title: string;
  score: number;
  reason: string;
  source: "ai" | "marked";
}

export interface Note {
  warning: boolean;
  text: string;
}

export interface JobView {
  id: number;
  input: string;
  name: string;
  source: string;
  state: JobState;
  presets: Platform[];
  added_at: number;
  finished_at: number | null;
  stage: string | null;
  progress: number;
  facts: Facts | null;
  summary: Summary | null;
  report: Report | null;
  error: string | null;
  notes: Note[];
}

export interface JobSpec {
  presets: Platform[];
  out_dir: string | null;
  reframe: ReframeMode | null;
  zoom: number | null;
  window_aspect: number;
  cursor_offset: number;
  focus_x: number;
  focus_y: number;
  cut_silence: boolean;
  captions: boolean;
  caption_prompt: string | null;
  split: boolean;
  part_max: number;
  chapters: boolean;
  chapter_min: number;
  clips?: boolean;
  clip_count?: number;
  clip_min?: number;
  clip_max?: number;
  clip_replay?: number;
  sharpen: number;
  clean_audio: boolean;
  noise?: "off" | "standard" | "ai";
  echo_cancel?: boolean;
  audio_track: number;
  system_volume: number;
  discord_mb: number;
  cpu: boolean;
  force: boolean;
  style: Style;
  /** Editor zooms and cuts; null: the ones saved next to the recording. */
  edit?: Edit | null;
}

/** scaler-core style.rs */
export interface Style {
  backdrop: string;
  padding: number;
  corners: number;
  shadow: number;
  click_rings: boolean;
  click_effect?: "ring" | "ripple" | "dot";
  click_color?: "white" | "yellow" | "teal" | "pink";
  cursor?: "off" | "normal" | "large" | "xl";
  landscape: boolean;
  zoom?: "off" | "2d" | "3d";
}

export interface Check {
  name: "ffmpeg" | "ffprobe" | "encoder" | "whisper" | "model" | string;
  ok: boolean;
  detail: string;
}

export interface Monitor {
  index: number;
  rect: { left: number; top: number; width: number; height: number };
  primary: boolean;
}

export type TrackerEvent =
  | { kind: "waiting"; url: string }
  | { kind: "connected"; obs_version: string }
  | { kind: "recording_started"; already: boolean }
  | { kind: "paused" }
  | { kind: "resumed" }
  | { kind: "status"; elapsed_s: number; clicks: number }
  | { kind: "saved"; path: string; clicks: number; duration_s: number }
  | { kind: "save_failed"; path: string; error: string }
  | { kind: "disconnected"; reason: string }
  | { kind: "stopped" };

export interface WatchStatus {
  folder: string | null;
  error: string | null;
}

// Instant replay (apps/desktop/src/replay.rs): keeps the last seconds of the screen, saved
// as a clip with the clip hotkey. Its settings live with the recorder's (same screen,
// microphone and system sound); this keeps the Rust side in step with them.

import { invoke } from "@tauri-apps/api/core";
import { toast } from "sonner";
import { create } from "zustand";

import { errorText, on } from "./backend";
import { basename } from "./format";
import { CLIP_HOTKEY_LABEL, useRec, type RecPrefs } from "./recorder";
import { useStore } from "./store";

export type ReplayEvent =
  | { kind: "on"; seconds: number }
  | { kind: "off" }
  | { kind: "paused" }
  | { kind: "saving" }
  | { kind: "saved"; path: string }
  | { kind: "failed"; error: string }
  | { kind: "not_on" };

export type ReplayPhase = "off" | "starting" | "on" | "paused" | "saving" | "error";

export const useReplay = create<{ phase: ReplayPhase; error: string | null }>(() => ({ phase: "off", error: null }));

export const REPLAY_LENGTHS = [15, 30, 60, 120, 300];

export function lengthLabel(s: number): string {
  return s < 60 ? `${s} s` : `${s / 60} min`;
}

/** What the Rust side should run for these preferences (null: off). */
function wanted(p: RecPrefs) {
  if (!p.replay) return null;
  const primary = useStore.getState().monitors.find((m) => m.primary)?.index ?? 0;
  // A window would have to be brought to the front to record it: use its screen instead.
  const source = p.mode === "area" && p.area ? { kind: "area", ...p.area } : { kind: "monitor", index: p.monitor ?? primary };
  return {
    source,
    microphone: p.microphone,
    system_audio: p.systemAudio,
    system_audio_device: p.systemAudioDevice,
    fps: p.fps,
    seconds: p.replaySeconds,
    folder: p.folder,
  };
}

let sent: string | null = null;

/** Start, restart or stop the buffer to match the preferences (only when they changed). */
export async function syncReplay(force = false) {
  const w = wanted(useRec.getState().prefs);
  const key = JSON.stringify(w);
  if (key === sent && !force) return;
  sent = key;
  if (w) useReplay.setState({ phase: "starting", error: null });
  try {
    await invoke("replay_set", { wanted: w });
    if (!w) useReplay.setState({ phase: "off", error: null });
  } catch (e) {
    sent = null;
    useReplay.setState({ phase: "error", error: errorText(e) });
    toast.error(`Instant replay did not start: ${errorText(e)}`);
  }
}

export function setReplay(on: boolean) {
  useRec.getState().setPrefs({ replay: on });
}

export function saveReplay() {
  void invoke("replay_save").catch((e) => toast.error(errorText(e)));
}

function onReplay(e: ReplayEvent) {
  switch (e.kind) {
    case "on":
      return useReplay.setState({ phase: "on", error: null });
    case "off":
      return useReplay.setState({ phase: "off", error: null });
    case "paused":
      return useReplay.setState({ phase: "paused" });
    case "saving":
      return useReplay.setState({ phase: "saving" });
    case "saved":
      useReplay.setState({ phase: "on" });
      toast.success(`Clip saved: ${basename(e.path)}`, {
        action: { label: "Edit", onClick: () => void import("./editor").then((m) => m.openInEditor(e.path)) },
      });
      return;
    case "failed":
      useReplay.setState((s) => ({ phase: s.phase === "saving" ? "on" : s.phase, error: e.error }));
      toast.error(`Clip not saved: ${e.error}`, { duration: 10000 });
      return;
    case "not_on":
      toast.info(`Instant replay is off. Turn it on in the Library to save the last moments with ${CLIP_HOTKEY_LABEL}.`, {
        action: { label: "Turn on", onClick: () => setReplay(true) },
        duration: 10000,
      });
      return;
  }
}

/** Main window: follow the buffer's events and the preference changes. */
export function subscribeReplay() {
  void invoke<{ on: boolean; paused: boolean; error: string | null }>("replay_status").then(
    (s) => s.on && useReplay.setState({ phase: "on" }),
    () => {},
  );
  let timer: ReturnType<typeof setTimeout> | null = null;
  const unsubPrefs = useRec.subscribe((s, before) => {
    if (s.prefs === before.prefs) return;
    if (timer) clearTimeout(timer);
    timer = setTimeout(() => void syncReplay(), 600);
  });
  const unsubMonitors = useStore.subscribe((s, before) => {
    if (s.monitors !== before.monitors) void syncReplay();
  });
  void syncReplay();
  return [
    on("replay", onReplay),
    Promise.resolve(() => {
      unsubPrefs();
      unsubMonitors();
    }),
  ];
}

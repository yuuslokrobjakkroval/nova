// Desktop app updates: Tauri's updater reads latest.json from the GitHub release
// (endpoint and public key in apps/desktop/tauri.conf.json), downloads the signed
// installer and runs it.

import { getVersion } from "@tauri-apps/api/app";
import { relaunch } from "@tauri-apps/plugin-process";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { toast } from "sonner";

import { errorText } from "./backend";
import { useStore } from "./store";

export type { UpdateInfo, UpdatePhase } from "./update-state";
import type { UpdateInfo } from "./update-state";

let pending: Update | null = null;

const set = (p: Partial<UpdateInfo>) => useStore.setState((s) => ({ update: { ...s.update, ...p } }));

export async function loadVersion() {
  try {
    set({ current: await getVersion() });
  } catch {
    /* not in Tauri */
  }
}

/** Look for a newer release. `quiet`: the automatic check at startup (no toast unless there is one). */
export async function checkForUpdate(quiet = false) {
  const phase = useStore.getState().update.phase;
  if (phase === "checking" || phase === "downloading" || phase === "installing") return;
  set({ phase: "checking", error: null });
  try {
    const u = await check({ timeout: 20000 });
    pending = u;
    if (u) {
      set({ phase: "available", version: u.version, notes: u.body ?? null, date: u.date ?? null, checkedAt: Date.now() });
      toast.info(`Scaler ${u.version} is available`, {
        action: { label: "View", onClick: () => useStore.getState().setPage("system") },
        duration: 10000,
      });
    } else {
      set({ phase: "latest", version: null, notes: null, checkedAt: Date.now() });
      if (!quiet) toast.success("You have the latest version");
    }
  } catch (e) {
    set({ phase: "error", error: friendly(errorText(e)), checkedAt: Date.now() });
    if (!quiet) toast.error(`Could not check for updates: ${friendly(errorText(e))}`);
  }
}

/** Download, install (the installer closes the app) and start the new version. */
export async function installUpdate() {
  if (!pending) return;
  set({ phase: "downloading", downloaded: 0, total: null, error: null });
  try {
    await pending.downloadAndInstall((ev) => {
      if (ev.event === "Started") set({ total: ev.data.contentLength ?? null });
      else if (ev.event === "Progress") useStore.setState((s) => ({ update: { ...s.update, downloaded: s.update.downloaded + ev.data.chunkLength } }));
      else if (ev.event === "Finished") set({ phase: "installing" });
    });
    set({ phase: "installing" });
    await relaunch();
  } catch (e) {
    set({ phase: "error", error: friendly(errorText(e)) });
    toast.error(`Update failed: ${friendly(errorText(e))}`);
  }
}

function friendly(msg: string): string {
  if (/404|not found|valid release JSON/i.test(msg)) return "no release has been published yet";
  if (/signature/i.test(msg)) return "the download's signature did not match, so it was not installed";
  if (/network|dns|connect|timed? ?out|error sending request/i.test(msg)) return "no connection to GitHub";
  return msg;
}

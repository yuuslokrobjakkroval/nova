// Desktop app updates: Tauri's updater reads latest.json from the GitHub release
// (endpoint and public key in apps/desktop/tauri.conf.json), downloads the signed
// installer and runs it.

import { getVersion } from "@tauri-apps/api/app";
import { relaunch } from "@tauri-apps/plugin-process";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { toast } from "sonner";

import { errorText } from "./backend";
import { useRec } from "./recorder";
import { useStore } from "./store";

export type { UpdateInfo, UpdatePhase } from "./update-state";
import type { UpdateInfo } from "./update-state";

let pending: Update | null = null;
let announced: string | null = null;

const HOURS_2 = 2 * 60 * 60 * 1000;
const MIN_30 = 30 * 60 * 1000;

/** Look for updates now and then while the app stays open, not only at start. */
export function watchForUpdates() {
  const due = (gap: number) => {
    const { autoUpdate } = useStore.getState().ui;
    const last = useStore.getState().update.checkedAt ?? 0;
    return autoUpdate && Date.now() - last > gap;
  };
  const timer = setInterval(() => due(HOURS_2) && void checkForUpdate(true), 10 * 60 * 1000);
  const onFocus = () => due(MIN_30) && void checkForUpdate(true);
  window.addEventListener("focus", onFocus);
  return () => {
    clearInterval(timer);
    window.removeEventListener("focus", onFocus);
  };
}

/** Something that an update (which closes the app) would cut short. */
function busy(): string | null {
  const st = useStore.getState();
  const exporting = Object.values(st.jobs).some((j) => j.state === "queued" || j.state === "running");
  if (useRec.getState().phase !== "idle") return "Finish the recording first, then update.";
  if (exporting) return "Exports are still running; update when they finish.";
  return null;
}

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
      // Once per version: the regular checks would otherwise repeat it.
      if (announced !== u.version) {
        announced = u.version;
        toast.info(`NovaScreen ${u.version} is available`, {
          description: "Installs over this version and restarts. Your recordings and settings stay.",
          action: { label: "Update now", onClick: () => void installUpdate() },
          duration: 20000,
        });
      }
    } else {
      set({ phase: "latest", version: null, notes: null, checkedAt: Date.now() });
      if (!quiet) toast.success("You have the latest version");
    }
  } catch (e) {
    const msg = errorText(e);
    // No release to read (none published, or the repository is private): nothing newer
    // to offer, so this is not an error worth showing.
    if (NO_RELEASE.test(msg)) {
      pending = null;
      set({ phase: "latest", version: null, notes: null, checkedAt: Date.now() });
      if (!quiet) toast.success("You have the latest version");
      return;
    }
    set({ phase: "error", error: friendly(msg), checkedAt: Date.now() });
    if (!quiet) toast.error(`Could not check for updates: ${friendly(msg)}`);
  }
}

const NO_RELEASE = /404|not found|valid release JSON/i;

/** Download, install (the installer closes the app) and start the new version. */
export async function installUpdate() {
  if (!pending) return;
  const why = busy();
  if (why) return void toast.error(why);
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
  if (/signature/i.test(msg)) return "the download's signature did not match, so it was not installed";
  if (/network|dns|connect|timed? ?out|error sending request/i.test(msg)) return "no connection to GitHub";
  return msg;
}

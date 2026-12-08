import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Loader2, Upload } from "@/components/icons";
import { toast } from "sonner";

import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { AppSidebar, MobileHeader } from "@/components/app-sidebar";
import { Player } from "@/components/player";
import { backend, on } from "@/lib/backend";
import { basename } from "@/lib/format";
import { isDesktop } from "@/lib/platform";
import { ExportsSheet } from "@/components/exports-sheet";
import { openInEditor } from "@/lib/editor";
import { fail, runDoctor, useStore } from "@/lib/store";
import type { JobView } from "@/lib/types";
import { checkForUpdate, loadVersion, watchForUpdates } from "@/lib/updater";
import { addFiles, connectEvents, loadJobs, uploadsBusy } from "@/lib/web";
import { LoginPage } from "@/pages/login";
import { EditPage } from "@/pages/edit";
import { QueuePage } from "@/pages/queue";
import { RecordPage } from "@/pages/record";
import { subscribeRecorder } from "@/lib/recorder";
import { SystemPage } from "@/pages/system";

/** Desktop: say when an export finishes (the exports drawer is usually closed). */
function jobFinishedToast(j: JobView) {
  if (useStore.getState().exportsOpen) return;
  const file = j.report?.outputs.flatMap((o) => o.files)[0]?.path;
  if (j.state === "done")
    toast.success(`Exported ${j.name}`, file ? { action: { label: "Show file", onClick: () => void backend.reveal(file).catch(fail) } } : undefined);
  else if (j.state === "failed") toast.error(`Export failed: ${j.name}`, { description: j.error ?? undefined, action: { label: "Details", onClick: () => useStore.setState({ exportsOpen: true }) } });
}

let booted = false; // the initial load runs once, even when StrictMode mounts twice

/** Desktop: subscribe to the Rust side's events and load the initial state. */
function useDesktop(onConfirmClose: () => void) {
  useEffect(() => {
    if (!isDesktop) return;
    const appWindow = getCurrentWindow();
    const leaveFullscreen = async (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented || event.repeat) return;
      try {
        if (await appWindow.isFullscreen()) await appWindow.setFullscreen(false);
      } catch (e) {
        fail(e);
      }
    };
    window.addEventListener("keydown", leaveFullscreen);
    const st = useStore.getState;
    const subs = [
      on("job", (j) => {
        const before = st().jobs[j.id]?.state;
        st().upsertJob(j);
        if (before && before !== j.state) jobFinishedToast(j);
      }),
      on("job-progress", (m) => st().progress(m.id, m.stage, m.progress)),
      on("tracker", (ev) => {
        useStore.setState((s) => ({ tracker: { running: ev.kind !== "stopped" && s.tracker.running, last: ev } }));
        if (ev.kind === "saved") toast.success(`Cursor log saved: ${basename(ev.path)}`);
        if (ev.kind === "save_failed") toast.error(`Cursor log not saved: ${ev.error}`);
      }),
      on("watch", (w) => w.error && toast.error(`Watch folder: ${w.error}`)),
      on("drop-hover", (h) => useStore.setState({ dropHover: h })),
      on("files-dropped", (paths) => {
        useStore.setState({ dropHover: false });
        // A recording dropped on the window opens in the editor.
        const video = paths.find((p) => /\.(mkv|mp4|mov|webm|m4v|flv|avi)$/i.test(p));
        if (video) void openInEditor(video);
        else toast.error("Drop a video file (mkv, mp4, mov…) to edit it.");
      }),
      on("confirm-close", onConfirmClose),
      ...subscribeRecorder(),
    ];

    if (!booted) {
      booted = true;
      void (async () => {
        try {
          const jobs = await backend.listJobs();
          useStore.setState({ jobs: Object.fromEntries(jobs.map((j) => [j.id, j])) });
        } catch (e) {
          fail(e);
        }
        void runDoctor();
        void loadVersion();
        backend.dataDir().then((d) => useStore.setState({ dataDir: d }), () => {});

        try {
          const monitors = await backend.monitors();
          useStore.setState({ monitors });
          const { ui, setUi } = st();
          if (ui.monitor === null || !monitors.some((m) => m.index === ui.monitor)) setUi({ monitor: monitors.find((m) => m.primary)?.index ?? 0 });
        } catch (e) {
          console.error(e);
        }

        // The OBS cursor tracker and the watch folder are gone from the app (the built-in
        // recorder logs the cursor itself); they no longer start on their own.

        // Look for a new version a little after start, so it never slows the window down.
        if (st().ui.autoUpdate && !import.meta.env.DEV) setTimeout(() => void checkForUpdate(true), 8000);
      })();
    }
    const stopWatching = import.meta.env.DEV ? () => {} : watchForUpdates();

    return () => {
      window.removeEventListener("keydown", leaveFullscreen);
      stopWatching();
      subs.forEach((p) => p.then((un) => un()));
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
}

/** Browser: log-in state, live events, drag and drop onto the page. */
function useWeb() {
  const authed = useStore((s) => s.authed);

  useEffect(() => {
    if (isDesktop || booted) return;
    booted = true;
    // The status call doubles as the "am I logged in?" check (401 sets authed = false).
    void runDoctor();
  }, []);

  useEffect(() => {
    if (isDesktop || !authed) return;
    loadJobs().catch(() => {});
    connectEvents();

    let depth = 0;
    const hasFiles = (e: DragEvent) => !!e.dataTransfer?.types.includes("Files");
    const enter = (e: DragEvent) => {
      if (!hasFiles(e)) return;
      depth++;
      useStore.setState({ dropHover: true });
    };
    const leave = () => {
      if (--depth <= 0) {
        depth = 0;
        useStore.setState({ dropHover: false });
      }
    };
    const over = (e: DragEvent) => e.preventDefault();
    const drop = (e: DragEvent) => {
      e.preventDefault();
      depth = 0;
      useStore.setState({ dropHover: false });
      if (e.dataTransfer?.files.length) void addFiles(e.dataTransfer.files);
    };
    const unload = (e: BeforeUnloadEvent) => {
      if (uploadsBusy()) e.preventDefault();
    };
    window.addEventListener("dragenter", enter);
    window.addEventListener("dragleave", leave);
    window.addEventListener("dragover", over);
    window.addEventListener("drop", drop);
    window.addEventListener("beforeunload", unload);
    return () => {
      window.removeEventListener("dragenter", enter);
      window.removeEventListener("dragleave", leave);
      window.removeEventListener("dragover", over);
      window.removeEventListener("drop", drop);
      window.removeEventListener("beforeunload", unload);
    };
  }, [authed]);
}

function DropOverlay() {
  const hover = useStore((s) => s.dropHover);
  if (!hover) return null;
  return (
    <div className="pointer-events-none fixed inset-0 z-50 grid place-items-center bg-background/70 backdrop-blur-sm animate-in fade-in-0">
      <div className="flex flex-col items-center gap-3 rounded-2xl border-2 border-dashed border-primary bg-card/80 px-16 py-12 shadow-2xl">
        <div className="grid size-16 place-items-center rounded-2xl bg-primary/15 text-primary">
          <Upload className="size-8" />
        </div>
        <div className="text-lg font-semibold">{isDesktop ? "Drop to edit" : "Drop to upload"}</div>
        <div className="text-sm text-muted-foreground">{isDesktop ? "A recording opens in the editor" : "Recordings, and their .cursor.json if you have one"}</div>
      </div>
    </div>
  );
}

export default function App() {
  const page = useStore((s) => s.page);
  const authed = useStore((s) => s.authed);
  const [closing, setClosing] = useState(false);
  useDesktop(() => setClosing(true));
  useWeb();
  const active = useStore((s) => Object.values(s.jobs).filter((j) => j.state === "queued" || j.state === "running").length);

  if (!isDesktop && authed === false) return <LoginPage />;
  if (!isDesktop && authed === null)
    return (
      <div className="grid h-full place-items-center text-muted-foreground">
        <Loader2 className="size-6 animate-spin" />
      </div>
    );

  return (
    <div className="flex h-full bg-background text-foreground">
      <AppSidebar />
      <div className="flex min-w-0 flex-1 flex-col">
        <MobileHeader />
        <main className="flex min-h-0 min-w-0 flex-1">
          {page === "record" && isDesktop && <RecordPage />}
          {page === "edit" && isDesktop && <EditPage />}
          {page === "queue" && !isDesktop && <QueuePage />}
          {page === "system" && <SystemPage />}
        </main>
      </div>
      <DropOverlay />
      {isDesktop && <ExportsSheet />}
      {!isDesktop && <Player />}

      <AlertDialog open={closing} onOpenChange={setClosing}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Quit while exporting?</AlertDialogTitle>
            <AlertDialogDescription>
              {active || "Some"} recording{active === 1 ? " is" : "s are"} still being processed. Quitting stops the current export; you can retry it next time.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Keep working</AlertDialogCancel>
            <AlertDialogAction variant="destructive" onClick={() => backend.quit().catch(fail)}>
              Quit anyway
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}

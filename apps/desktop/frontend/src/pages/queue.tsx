import { useRef } from "react";
import { ArrowUp, Download, Film, FolderPlus, MousePointerClick, Plus, RotateCcw, SlidersHorizontal, Sparkles, Trash2, Upload, WifiOff, X } from "@/components/icons";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Progress } from "@/components/ui/progress";
import { ScrollArea } from "@/components/ui/scroll-area";
import { JobCard } from "@/components/job-card";
import { PageHeader } from "@/components/bits";
import { SettingsPanel, SettingsSheet, useSettingsBrief } from "@/components/settings-panel";
import { backend } from "@/lib/backend";
import { platformName, size } from "@/lib/format";
import { isDesktop } from "@/lib/platform";
import { addPaths, clearFinished, fail, useStore } from "@/lib/store";
import { addFiles, cancelUpload, removeUpload, retryUpload, type UploadView } from "@/lib/web";
import { cn } from "@/lib/utils";

async function pickFiles() {
  try {
    await addPaths(await backend.pickFiles());
  } catch (e) {
    fail(e);
  }
}

async function pickFolder() {
  try {
    const d = await backend.pickFolder("Add every recording in this folder");
    if (d) await addPaths([d]);
  } catch (e) {
    fail(e);
  }
}

function DropZone({ compact }: { compact: boolean }) {
  const hover = useStore((s) => s.dropHover);
  const presets = useStore((s) => s.settings.presets);
  const input = useRef<HTMLInputElement>(null);
  const size_ = compact ? "sm" : "default";

  return (
    <div
      className={cn(
        "relative flex items-center rounded-xl border-2 border-dashed transition-colors",
        hover ? "border-primary bg-primary/8" : "border-border hover:border-muted-foreground/40",
        compact ? "flex-wrap gap-4 px-5 py-4" : "flex-col justify-center gap-4 px-6 py-12 text-center sm:px-8 sm:py-14",
      )}
    >
      <div className={cn("grid shrink-0 place-items-center rounded-xl bg-primary/10 text-primary", compact ? "size-10" : "size-14")}>
        <Upload className={compact ? "size-5" : "size-7"} />
      </div>
      <div className={cn("min-w-0", compact && "flex-1")}>
        <div className={cn("font-medium", compact ? "text-sm" : "text-lg")}>{isDesktop ? "Drop OBS recordings here" : "Upload recordings"}</div>
        <div className="text-xs text-muted-foreground">
          {!presets.length ? (
            "Choose a platform in the export settings first."
          ) : isDesktop ? (
            <>They become {presets.map(platformName).join(", ")} exports with the settings on the right.</>
          ) : (
            <>
              Drop files or choose them · mkv, mp4, mov. Add the <code className="rounded bg-muted px-1">.cursor.json</code> from the tracker for auto-zoom.
            </>
          )}
        </div>
      </div>
      <div className="flex shrink-0 gap-2">
        {isDesktop ? (
          <>
            <Button size={size_} onClick={pickFiles}>
              <Plus /> Add recordings
            </Button>
            <Button size={size_} variant="outline" onClick={pickFolder}>
              <FolderPlus /> Folder
            </Button>
          </>
        ) : (
          <>
            <Button size={size_} onClick={() => input.current?.click()}>
              <Plus /> Choose files
            </Button>
            <input
              ref={input}
              type="file"
              multiple
              hidden
              accept=".mkv,.mp4,.mov,.flv,.ts,.json,video/*"
              onChange={(e) => {
                if (e.target.files?.length) void addFiles(e.target.files);
                e.target.value = "";
              }}
            />
          </>
        )}
      </div>
    </div>
  );
}

const UPLOAD_LABEL: Record<UploadView["state"], string> = {
  waiting: "Waiting to upload",
  uploading: "Uploading",
  retrying: "Connection lost",
  finishing: "Starting the job…",
  failed: "Upload failed",
  cancelled: "Cancelled",
};

function UploadCard({ u }: { u: UploadView }) {
  const pct = Math.min(100, Math.floor((u.sent / u.size) * 100));
  const left = u.speed > 0 ? (u.size - u.sent) / u.speed : 0;
  const stopped = u.state === "failed" || u.state === "cancelled";
  return (
    <div className={cn("rounded-xl border bg-card shadow-xs", u.state === "failed" ? "border-destructive/30" : "border-primary/30")}>
      <div className="flex items-start gap-3 p-4">
        <div className={cn("grid size-9 shrink-0 place-items-center rounded-lg", u.state === "failed" ? "bg-destructive/15 text-destructive" : u.state === "retrying" ? "bg-warning/15 text-warning" : "bg-primary/15 text-primary")}>
          {u.state === "retrying" ? <WifiOff className="size-4" /> : <ArrowUp className="size-4" />}
        </div>
        <div className="min-w-0 flex-1">
          <div className="truncate text-sm font-medium">{u.name}</div>
          <div className="mt-1 flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground">
            <span className="tabular-nums">{size(u.size)}</span>
            {u.cursor && (
              <Badge variant="outline" className="h-5 gap-1 border-success/30 text-success">
                <MousePointerClick /> cursor log
              </Badge>
            )}
          </div>
        </div>
        <div className="flex shrink-0 gap-1">
          {stopped ? (
            <>
              <Button variant="secondary" size="sm" onClick={() => retryUpload(u.key)}>
                <RotateCcw /> Retry
              </Button>
              <Button variant="ghost" size="icon-sm" aria-label="Remove" onClick={() => removeUpload(u.key)}>
                <X />
              </Button>
            </>
          ) : (
            u.state !== "finishing" && (
              <Button variant="outline" size="sm" onClick={() => cancelUpload(u.key)}>
                <X /> Cancel
              </Button>
            )
          )}
        </div>
      </div>
      <div className="space-y-1.5 border-t px-4 py-3">
        <div className="flex items-baseline justify-between gap-3 text-xs">
          <span className="min-w-0 truncate">
            <span className="font-medium">{UPLOAD_LABEL[u.state]}</span>
            {u.state === "uploading" && u.sent > 0 && (
              <span className="ml-2 text-muted-foreground tabular-nums">
                {size(u.sent)} of {size(u.size)} · {size(u.speed)}/s
                {left > 2 && ` · ${left < 90 ? `${Math.round(left)} s` : `${Math.round(left / 60)} min`} left`}
              </span>
            )}
          </span>
          <span className="font-mono tabular-nums text-muted-foreground">{pct}%</span>
        </div>
        <Progress value={pct} className="h-1.5" />
        {u.error && <p className={cn("text-xs", u.state === "failed" ? "text-destructive" : "text-warning")}>{u.error}</p>}
      </div>
    </div>
  );
}

function EmptyHints() {
  const items = isDesktop
    ? [
        { icon: <Film className="size-4" />, title: "Any OBS recording", text: "MKV or MP4, any resolution. Recordings are never changed; exports are new files." },
        { icon: <Sparkles className="size-4" />, title: "Sharper on every app", text: "TikTok gets a vertical cut with captions, YouTube a crisp 1440p, Discord a file under your limit." },
      ]
    : [
        { icon: <Upload className="size-4" />, title: "Upload from anywhere", text: "Big files go up in pieces. If the connection drops, the upload carries on where it stopped." },
        { icon: <Download className="size-4" />, title: "Download the exports", text: "The server's GPU makes them. Play them here first. Finished jobs are deleted after a few days." },
      ];
  return (
    <div className="grid gap-3 sm:grid-cols-2">
      {items.map((i) => (
        <div key={i.title} className="flex gap-3 rounded-xl border bg-card/50 p-4">
          <div className="grid size-8 shrink-0 place-items-center rounded-lg bg-muted text-muted-foreground">{i.icon}</div>
          <div>
            <div className="text-sm font-medium">{i.title}</div>
            <div className="text-xs leading-relaxed text-muted-foreground">{i.text}</div>
          </div>
        </div>
      ))}
    </div>
  );
}

export function QueuePage() {
  const jobs = useStore((s) => s.jobs);
  const uploads = useStore((s) => s.uploads);
  const brief = useSettingsBrief();
  const list = Object.values(jobs).sort((a, b) => b.id - a.id);
  const active = list.filter((j) => j.state === "queued" || j.state === "running").length;
  const finished = list.length - active;
  const empty = list.length === 0 && uploads.length === 0;

  return (
    <div className="flex min-h-0 flex-1">
      <div className="flex min-w-0 flex-1 flex-col">
        <PageHeader
          title="Queue"
          description={list.length ? (active ? `${active} to do · ${finished} finished` : `All ${list.length} finished`) : isDesktop ? "Add a recording to get started" : "Upload a recording to get started"}
        >
          {finished > 0 && (
            <Button variant="ghost" size="sm" onClick={() => void clearFinished()} title={isDesktop ? "Remove finished jobs from the list" : "Delete finished jobs and their exports from the server"}>
              <Trash2 /> <span className="hidden sm:inline">Clear finished</span>
            </Button>
          )}
          <Button variant="outline" size="sm" className="min-[900px]:hidden" onClick={() => useStore.setState({ settingsOpen: true })}>
            <SlidersHorizontal /> <span className="max-w-40 truncate">{brief}</span>
          </Button>
        </PageHeader>
        <ScrollArea className="min-h-0 flex-1">
          <div className="mx-auto max-w-4xl space-y-4 p-4 sm:p-6">
            <DropZone compact={!empty} />
            {uploads.map((u) => (
              <UploadCard key={u.key} u={u} />
            ))}
            {empty ? <EmptyHints /> : list.map((j) => <JobCard key={j.id} j={j} />)}
          </div>
        </ScrollArea>
      </div>
      <SettingsPanel />
      <SettingsSheet />
    </div>
  );
}

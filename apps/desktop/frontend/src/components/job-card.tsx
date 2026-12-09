import { useEffect, useState } from "react";
import { Download } from "@/components/icons";
import {
  AlertTriangle,
  Ban,
  CheckCircle2,
  ChevronDown,
  Clock,
  Copy,
  Eye,
  FileText,
  Clapperboard,
  FolderOpen,
  Loader2,
  MoreHorizontal,
  MousePointerClick,
  Play,
  RotateCcw,
  SkipForward,
  Trash2,
  X,
  XCircle,
  FolderSync,
  Sparkles,
  Star,
} from "@/components/icons";

import { Alert, AlertDescription } from "@/components/ui/alert";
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
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Progress } from "@/components/ui/progress";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { PlatformBadge } from "@/components/bits";
import { backend } from "@/lib/backend";
import { basename, dirname, duration, size, timeLeft } from "@/lib/format";
import { isDesktop } from "@/lib/platform";
import { cancelJob, copyText, fail, removeJob, retryJob, useStore } from "@/lib/store";
import { web } from "@/lib/web";
import { openInEditor } from "@/lib/editor";
import type { JobState, JobView } from "@/lib/types";
import { cn } from "@/lib/utils";

const STATE: Record<JobState, { label: string; icon: React.ReactNode; ring: string }> = {
  queued: { label: "Waiting", icon: <Clock className="size-4" />, ring: "bg-muted text-muted-foreground" },
  running: { label: "Working", icon: <Loader2 className="size-4 animate-spin" />, ring: "bg-primary/15 text-primary" },
  done: { label: "Done", icon: <CheckCircle2 className="size-4" />, ring: "bg-success/15 text-success" },
  skipped: { label: "Already done", icon: <SkipForward className="size-4" />, ring: "bg-muted text-muted-foreground" },
  failed: { label: "Failed", icon: <XCircle className="size-4" />, ring: "bg-destructive/15 text-destructive" },
  cancelled: { label: "Cancelled", icon: <Ban className="size-4" />, ring: "bg-muted text-muted-foreground" },
};

function summaryLine(j: JobView): string | null {
  const s = j.summary;
  if (!s) return null;
  const bits = [s.reframe === "auto-zoom" ? "Auto-zoom" : s.reframe === "fit" ? "Whole screen" : "Crop"];
  if (s.parts > 1 && j.presets.some((p) => p !== "youtube")) bits.push(`${s.parts} parts`);
  if (s.chapters) bits.push(`${s.chapters} chapters`);
  if (s.captions) bits.push("captions");
  if (s.clips) bits.push(`${s.clips} clip${s.clips === 1 ? "" : "s"}`);
  if (Math.abs(s.output_duration_s - s.duration_s) > 0.5) bits.push(`${duration(s.duration_s)} → ${duration(s.output_duration_s)} after cutting pauses`);
  bits.push(s.encoder);
  return bits.join(" · ");
}

function RunningProgress({ j }: { j: JobView }) {
  const started = useStore((s) => s.stageStart[j.id]);
  const [, tick] = useState(0);
  useEffect(() => {
    const t = setInterval(() => tick((n) => n + 1), 1000);
    return () => clearInterval(t);
  }, []);
  const pct = Math.round((j.progress || 0) * 100);
  const left = started && started.stage === j.stage ? timeLeft((performance.now() - started.at) / 1000, j.progress) : "";
  return (
    <div className="space-y-1.5">
      <div className="flex items-baseline justify-between gap-3 text-xs">
        <span className="min-w-0 truncate">
          <span className="font-medium text-foreground">{j.stage || "Starting…"}</span>
          {left && <span className="ml-2 text-muted-foreground">{left}</span>}
        </span>
        <span className="font-mono tabular-nums text-muted-foreground">{pct}%</span>
      </div>
      <Progress value={pct} className="h-1.5" />
    </div>
  );
}

function IconAction({ label, onClick, href, children }: { label: string; onClick?: () => void; href?: string; children: React.ReactNode }) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        {href ? (
          <Button variant="ghost" size="icon-xs" aria-label={label} asChild>
            <a href={href} download>
              {children}
            </a>
          </Button>
        ) : (
          <Button variant="ghost" size="icon-xs" onClick={onClick} aria-label={label}>
            {children}
          </Button>
        )}
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  );
}

/** Play / show-in-folder on the desktop; play in the page / download in a browser. */
function FileActions({ jobId, path, playable = true }: { jobId: number; path: string; playable?: boolean }) {
  if (isDesktop) {
    return (
      <>
        {playable && (
          <IconAction label="Play" onClick={() => void backend.openPath(path).catch(fail)}>
            <Play />
          </IconAction>
        )}
        <IconAction label="Show in folder" onClick={() => void backend.reveal(path).catch(fail)}>
          <FolderOpen />
        </IconAction>
      </>
    );
  }
  return (
    <>
      {playable && (
        <IconAction label="Play" onClick={() => useStore.setState({ player: { title: basename(path), url: web.fileUrl(jobId, path, true) } })}>
          <Play />
        </IconAction>
      )}
      <IconAction label="Download" href={web.fileUrl(jobId, path)}>
        <Download />
      </IconAction>
    </>
  );
}

export function JobCard({ j }: { j: JobView }) {
  const [confirmDelete, setConfirmDelete] = useState(false);
  const st = STATE[j.state];
  const f = j.facts;
  const active = j.state === "queued" || j.state === "running";
  const finished = !active;
  const r = j.report;
  const warnings = j.notes.filter((n) => n.warning);
  const info = j.notes.filter((n) => !n.warning);
  const tips = (j.state === "done" && f?.tips) || [];
  const line = summaryLine(j);

  const act = (fn: () => Promise<unknown>) => () => void fn().catch(fail);
  const firstOutput = r?.outputs[0]?.files[0]?.path;

  return (
    <div
      className={cn(
        "group/job rounded-xl border bg-card text-card-foreground shadow-xs transition-colors",
        j.state === "running" && "border-primary/40 ring-1 ring-primary/15",
        j.state === "failed" && "border-destructive/30",
      )}
    >
      {/* head */}
      <div className="flex items-start gap-3 p-4">
        <Tooltip>
          <TooltipTrigger asChild>
            <div className={cn("grid size-9 shrink-0 place-items-center rounded-lg", st.ring)}>{st.icon}</div>
          </TooltipTrigger>
          <TooltipContent>{st.label}</TooltipContent>
        </Tooltip>

        <div className="min-w-0 flex-1">
          <div className="truncate text-sm font-medium selectable" title={j.input}>
            {j.name}
          </div>
          <div className="mt-1 flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground">
            {j.source === "watch" && (
              <Badge variant="outline" className="h-5 gap-1">
                <FolderSync /> watch folder
              </Badge>
            )}
            {j.presets.map((p) => (
              <PlatformBadge key={p} p={p} />
            ))}
            {f && (
              <span className="tabular-nums">
                {f.width}×{f.height} · {Math.round(f.fps)} fps · {duration(f.duration_s)}
              </span>
            )}
            {f?.cursor_log && (
              <Badge variant="outline" className="h-5 gap-1 border-success/30 text-success">
                <MousePointerClick /> cursor log
              </Badge>
            )}
          </div>
        </div>

        <div className="flex shrink-0 items-center gap-1">
          {active && (
            <Button variant="outline" size="sm" onClick={() => void cancelJob(j.id)}>
              <X /> Cancel
            </Button>
          )}
          {j.state === "done" && isDesktop && (
            <Button variant="secondary" size="sm" onClick={act(() => backend.openPath(dirname(firstOutput || j.input)))}>
              <FolderOpen /> Open folder
            </Button>
          )}
          {(j.state === "failed" || j.state === "cancelled") && (
            <Button variant="secondary" size="sm" onClick={() => void retryJob(j.id)}>
              <RotateCcw /> Retry
            </Button>
          )}
          {finished && (
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button variant="ghost" size="icon-sm" aria-label="More">
                  <MoreHorizontal />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end" className="w-52">
                <DropdownMenuItem onSelect={() => void retryJob(j.id)}>
                  <RotateCcw /> {j.state === "done" || j.state === "skipped" ? "Redo with current settings" : "Retry with current settings"}
                </DropdownMenuItem>
                {isDesktop && (
                  <DropdownMenuItem onSelect={() => void openInEditor(j.input)}>
                    <Clapperboard /> Edit zooms and cuts
                  </DropdownMenuItem>
                )}
                {isDesktop && (
                  <DropdownMenuItem onSelect={act(() => backend.reveal(j.input))}>
                    <Eye /> Show recording
                  </DropdownMenuItem>
                )}
                <DropdownMenuSeparator />
                <DropdownMenuItem variant="destructive" onSelect={() => (isDesktop ? void removeJob(j.id) : setConfirmDelete(true))}>
                  <Trash2 /> {isDesktop ? "Remove from list" : "Delete from server"}
                </DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
          )}
        </div>
      </div>

      {/* body */}
      {((j.state === "queued" && !isDesktop) || j.state === "running" || line || j.state === "skipped" || r || j.error || warnings.length > 0 || info.length > 0 || tips.length > 0) && (
        <div className="space-y-3 border-t px-4 py-3">
          {j.state === "running" && <RunningProgress j={j} />}
          {j.state === "queued" && !isDesktop && <p className="text-xs text-muted-foreground">Waiting for the GPU…</p>}
          {line && <p className="text-xs text-muted-foreground">{line}</p>}
          {j.state === "skipped" && (
            <p className="text-xs text-muted-foreground">
              Every export already exists. Turn on <i>Overwrite existing exports</i> under Advanced and choose Redo to make them again.
            </p>
          )}

          {r && (r.outputs.length > 0 || r.captions_file) && (
            <div className="divide-y rounded-lg border bg-muted/30">
              {r.outputs.flatMap((o) =>
                o.files.map((file, i) => (
                  <div key={file.path} className="flex items-center gap-3 px-3 py-2">
                    <div className="w-[72px] shrink-0">{i === 0 && <PlatformBadge p={o.platform} />}</div>
                    <div className="min-w-0 flex-1">
                      <div className="truncate text-xs font-medium selectable" title={file.path}>
                        {basename(file.path)}
                      </div>
                      <div className="text-[11px] tabular-nums text-muted-foreground">
                        {file.width}×{file.height} · {duration(file.duration_s)} · {size(file.bytes)}
                      </div>
                    </div>
                    <div className="flex shrink-0 gap-0.5 opacity-80 transition-opacity group-hover/job:opacity-100">
                      <FileActions jobId={j.id} path={file.path} />
                    </div>
                  </div>
                )),
              )}
              {r.captions_file && (
                <div className="flex items-center gap-3 px-3 py-2">
                  <div className="w-[72px] shrink-0">
                    <Badge variant="outline" className="gap-1">
                      <FileText /> Captions
                    </Badge>
                  </div>
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-xs font-medium selectable">{basename(r.captions_file)}</div>
                    <div className="text-[11px] text-muted-foreground">Upload to YouTube as subtitles</div>
                  </div>
                  <FileActions jobId={j.id} path={r.captions_file} playable={false} />
                </div>
              )}
            </div>
          )}

          {r?.clip_output && r.clip_output.files.length > 0 && (
            <div className="rounded-lg border bg-muted/30">
              <div className="flex items-center gap-1.5 border-b px-3 py-1.5 text-xs text-muted-foreground">
                <Sparkles className="size-3.5" /> Clips: the best moments, ready to post as shorts
              </div>
              <div className="divide-y">
                {r.clip_output.files.map((file, i) => {
                  const c = r.clips?.[i];
                  return (
                    <div key={file.path} className="flex items-center gap-3 px-3 py-2">
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-1.5 truncate text-xs font-medium selectable" title={file.path}>
                          {c?.source === "marked" && <Star className="size-3 shrink-0 fill-current text-amber-400" />}
                          <span className="truncate">{c?.title || basename(file.path)}</span>
                        </div>
                        <div className="truncate text-[11px] tabular-nums text-muted-foreground" title={c?.reason || undefined}>
                          {c ? `${duration(c.start)} to ${duration(c.end)} · ` : ""}
                          {duration(file.duration_s)} · {size(file.bytes)}
                          {c?.source === "ai" ? ` · ${c.score}/10${c.reason ? ` · ${c.reason}` : ""}` : c?.source === "marked" ? " · marked while recording" : ""}
                        </div>
                      </div>
                      <div className="flex shrink-0 gap-0.5 opacity-80 transition-opacity group-hover/job:opacity-100">
                        <FileActions jobId={j.id} path={file.path} />
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          )}

          {r?.failed.map((x) => (
            <Alert key={`${x.platform}-${x.error.slice(0, 20)}`} variant="destructive">
              <XCircle />
              <AlertDescription className="selectable">
                <b className="font-medium">{x.platform}</b>: {x.error}
              </AlertDescription>
            </Alert>
          ))}

          {r?.chapters && (
            <div className="rounded-lg border">
              <div className="flex items-center justify-between gap-2 border-b px-3 py-1.5">
                <span className="text-xs text-muted-foreground">YouTube chapters: paste into the description</span>
                <Button variant="ghost" size="xs" onClick={() => copyText(r.chapters!)}>
                  <Copy /> Copy
                </Button>
              </div>
              <pre className="max-h-40 overflow-auto px-3 py-2 font-mono text-xs leading-relaxed">{r.chapters}</pre>
            </div>
          )}

          {j.error && (
            <Alert variant="destructive">
              <XCircle />
              <AlertDescription className="selectable break-all whitespace-pre-wrap">{j.error}</AlertDescription>
            </Alert>
          )}

          {warnings.map((w, i) => (
            <div key={i} className="flex gap-2 text-xs text-warning">
              <AlertTriangle className="mt-px size-3.5 shrink-0" />
              <span className="selectable">{w.text}</span>
            </div>
          ))}

          {(info.length > 0 || tips.length > 0) && (
            <Collapsible>
              <CollapsibleTrigger className="group/c flex items-center gap-1 text-xs text-muted-foreground hover:text-foreground">
                <ChevronDown className="size-3.5 transition-transform group-data-[state=open]/c:rotate-180" />
                Details{tips.length ? " and recording tips" : ""}
              </CollapsibleTrigger>
              <CollapsibleContent>
                <ul className="mt-2 list-disc space-y-1 pl-5 text-xs text-muted-foreground selectable">
                  {info.map((n, i) => (
                    <li key={`n${i}`}>{n.text}</li>
                  ))}
                  {tips.map((t, i) => (
                    <li key={`t${i}`}>
                      <span className="font-medium text-foreground">Tip:</span> {t}
                    </li>
                  ))}
                </ul>
              </CollapsibleContent>
            </Collapsible>
          )}
        </div>
      )}

      <AlertDialog open={confirmDelete} onOpenChange={setConfirmDelete}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete {j.name}?</AlertDialogTitle>
            <AlertDialogDescription>The upload and its exports are removed from the server. Download anything you still need first.</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Keep it</AlertDialogCancel>
            <AlertDialogAction variant="destructive" onClick={() => void removeJob(j.id)}>
              Delete
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}

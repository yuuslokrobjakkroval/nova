// The built-in screen recorder: a live-ish preview of what will be recorded in the middle,
// Start recording under it, and every setting in one panel on the right. "Source" opens a
// picker with pictures of each screen and window.

import { useCallback, useEffect, useState } from "react";
import {
  AppWindow,
  AudioLines,
  Camera,
  CameraOff,
  Check,
  ChevronDown,
  Circle,
  Clapperboard,
  Crop,
  FolderOpen,
  Loader2,
  Mic,
  MicOff,
  Monitor as MonitorIcon,
  MousePointer2,
  Play,
  RefreshCw,
  Search,
  Square,
  Timer,
  Upload,
  Volume2,
  VolumeX,
  Film,
  EyeOff,
  Download,
} from "@/components/icons";
import { invoke } from "@tauri-apps/api/core";

import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import SegmentedControl from "@/components/arc/segmented-control/segmented-control";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { VoicePicker } from "@/components/pickers";
import { backend } from "@/lib/backend";
import { basename, duration, size } from "@/lib/format";
import {
  CLIP_HOTKEY_LABEL,
  HOTKEY_LABEL,
  blocker,
  cancelCountdown,
  loadSources,
  pickArea,
  refreshWindows,
  stopRecording,
  startRecording,
  useRec,
  type RecPrefs,
  type WindowInfo,
} from "@/lib/recorder";
import { addPaths, fail } from "@/lib/store";
import { openInEditor } from "@/lib/editor";
import { cn } from "@/lib/utils";
import type { Monitor } from "@/lib/types";

// Stable empties for store selectors (a new [] each time would re-render forever).
const NO_MONITORS: Monitor[] = [];
const NO_WINDOWS: WindowInfo[] = [];

/** A PNG data URL of a screen or a window (scaler-capture thumb.rs), or null. */
function thumbnail(src: { monitor: number } | { window: string }, width: number): Promise<string | null> {
  return invoke<string | null>("rec_thumbnail", { ...src, width }).catch(() => null);
}

export function RecordPage() {
  const phase = useRec((s) => s.phase);
  const sources = useRec((s) => s.sources);
  const [picker, setPicker] = useState(false);

  useEffect(() => {
    if (!useRec.getState().sources) void loadSources();
  }, []);

  const busy = phase !== "idle";

  return (
    <div className="flex min-h-0 min-w-0 flex-1">
      <main className="flex min-w-0 flex-1 flex-col items-center overflow-y-auto bg-muted/30 px-8 py-8">
        <div className="flex w-full max-w-4xl flex-1 flex-col items-center justify-center gap-6">
          <Stage onPick={() => setPicker(true)} />
          <RecordBar />
          <TakeCard />
          {sources && !sources.nvenc && (
            <p className="text-center text-xs text-muted-foreground">No NVIDIA encoder was found, so recordings use the CPU (x264). They look the same but use more CPU.</p>
          )}
        </div>
      </main>
      <aside className={cn("w-[22rem] shrink-0 overflow-y-auto border-l bg-card", busy && "pointer-events-none opacity-60")}>
        <Panel onPick={() => setPicker(true)} />
      </aside>
      <SourcePicker open={picker} onOpenChange={setPicker} />
      <Countdown />
    </div>
  );
}

// ---- what will be recorded ---------------------------------------------------------------

function sourceLabel(p: RecPrefs, monitors: Monitor[]): string {
  if (p.mode === "area") return p.area ? `Area ${p.area.width} × ${p.area.height}` : "Select an area";
  if (p.mode === "window") return p.window?.title ?? "Choose a window";
  return monitors.length > 1 ? `Screen ${(p.monitor ?? 0) + 1}` : "Full screen";
}

/** The preview: a picture of the chosen screen or window, refreshed every few seconds. */
function Stage({ onPick }: { onPick: () => void }) {
  const prefs = useRec((s) => s.prefs);
  const monitors = useRec((s) => s.sources?.monitors ?? NO_MONITORS);
  const defaultSpeaker = useRec((s) => s.sources?.devices.speaker);
  const phase = useRec((s) => s.phase);
  const [pic, setPic] = useState<string | null>(null);

  const monitorIndex = prefs.mode === "area" ? (prefs.area?.monitor ?? prefs.monitor ?? 0) : (prefs.monitor ?? 0);
  const src = prefs.mode === "window" ? (prefs.window ? { window: prefs.window.hwnd } : null) : monitors.length ? { monitor: monitorIndex } : null;
  const key = src ? JSON.stringify(src) : "";

  useEffect(() => {
    setPic(null);
    if (!key || phase !== "idle") return;
    const s = JSON.parse(key) as { monitor: number } | { window: string };
    let live = true;
    const grab = () => {
      if (document.visibilityState === "visible") void thumbnail(s, 1280).then((p) => live && setPic(p));
    };
    grab();
    const t = setInterval(grab, 3000);
    return () => {
      live = false;
      clearInterval(t);
    };
  }, [key, phase]);

  const m = monitors.find((x) => x.index === monitorIndex);
  const area = prefs.mode === "area" && prefs.area && m ? prefs.area : null;

  return (
    <div className="relative aspect-video w-full overflow-hidden rounded-2xl bg-neutral-950 shadow-2xl ring-1 ring-black/10">
      {pic ? (
        <img src={pic} alt="" className="absolute inset-0 size-full object-contain" draggable={false} />
      ) : (
        <button type="button" onClick={onPick} className="absolute inset-0 flex flex-col items-center justify-center gap-2 text-white/70 transition hover:text-white">
          {phase === "idle" ? (
            <>
              <MonitorIcon className="size-7" />
              <span className="text-sm font-medium">{src ? "Loading a preview…" : "Choose what to record"}</span>
              <span className="text-xs text-white/45">A screen, a window or an area</span>
            </>
          ) : (
            <span className="text-sm">Recording…</span>
          )}
        </button>
      )}
      {area && m && pic && (
        <div
          className="absolute rounded-sm border-2 border-dashed border-cyan-300 shadow-[0_0_0_9999px_rgba(0,0,0,0.5)]"
          style={{
            left: `${(area.x / m.rect.width) * 100}%`,
            top: `${(area.y / m.rect.height) * 100}%`,
            width: `${(area.width / m.rect.width) * 100}%`,
            height: `${(area.height / m.rect.height) * 100}%`,
          }}
        />
      )}
      <button
        type="button"
        onClick={onPick}
        className="absolute top-3 left-3 flex max-w-[70%] items-center gap-2 rounded-full bg-black/65 px-3 py-1.5 text-xs font-medium text-white backdrop-blur transition hover:bg-black/80"
      >
        <span className={cn("size-2 shrink-0 rounded-full", phase === "recording" ? "animate-pulse bg-red-500" : "bg-red-500/80")} />
        <span className="truncate">{sourceLabel(prefs, monitors)}</span>
        <ChevronDown className="size-3.5 shrink-0 opacity-70" />
      </button>
      <div className="absolute bottom-3 left-3 flex gap-1.5">
        <StageChip on={!!prefs.microphone} icon={prefs.microphone ? <Mic /> : <MicOff />} label={prefs.microphone ?? "No microphone"} />
        <StageChip on={prefs.systemAudio} icon={prefs.systemAudio ? <Volume2 /> : <VolumeX />} label={prefs.systemAudio ? (prefs.systemAudioDevice ?? defaultSpeaker ?? "System sound") : "No system sound"} />
        <StageChip on={!!prefs.camera} icon={prefs.camera ? <Camera /> : <CameraOff />} label={prefs.camera ?? "No camera"} />
      </div>
    </div>
  );
}

function StageChip({ on, icon, label }: { on: boolean; icon: React.ReactNode; label: string }) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <span className={cn("grid size-8 place-items-center rounded-full bg-black/65 backdrop-blur [&_svg]:size-4", on ? "text-white" : "text-white/40")}>{icon}</span>
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  );
}

// ---- start / stop ------------------------------------------------------------------------

function RecordBar() {
  const phase = useRec((s) => s.phase);
  const elapsed = useRec((s) => s.elapsed);
  const bytes = useRec((s) => s.bytes);
  const marks = useRec((s) => s.marks);
  const prefs = useRec((s) => s.prefs);
  const ready = useRec((s) => !!s.sources);
  const why = blocker(prefs);

  if (phase === "recording" || phase === "starting" || phase === "finishing")
    return (
      <div className="flex w-full max-w-md items-center gap-4 rounded-2xl border border-tiktok/30 bg-card p-4 shadow-sm">
        <span className="relative flex size-3">
          <span className="absolute inset-0 animate-ping rounded-full bg-tiktok opacity-60" />
          <span className="relative size-3 rounded-full bg-tiktok" />
        </span>
        <div className="flex-1">
          <div className="text-2xl font-semibold tabular-nums">{duration(elapsed)}</div>
          <div className="text-xs text-muted-foreground">
            {phase === "finishing" ? "Saving the recording…" : phase === "starting" ? "Starting…" : `${size(bytes)} · ${HOTKEY_LABEL} stops it from anywhere`}
          </div>
          {phase === "recording" && (
            <div className="text-xs text-muted-foreground">
              {marks > 0 ? `${marks} moment${marks === 1 ? "" : "s"} marked for clips · ` : ""}
              {CLIP_HOTKEY_LABEL} clips the last moments
            </div>
          )}
        </div>
        <Button size="lg" variant="destructive" onClick={() => void stopRecording()} disabled={phase === "finishing"}>
          {phase === "finishing" ? <Loader2 className="animate-spin" /> : <Square className="fill-current" />}
          {phase === "finishing" ? "Saving" : "Stop"}
        </Button>
      </div>
    );

  return (
    <div className="flex flex-col items-center gap-2.5">
      <Button
        size="lg"
        className="h-12 gap-2.5 rounded-full bg-tiktok px-8 text-base text-white shadow-lg shadow-tiktok/25 hover:bg-tiktok/90"
        disabled={!!why || !ready || phase !== "idle"}
        onClick={() => void startRecording()}
      >
        <Circle className="fill-current" /> Start recording
      </Button>
      <p className="text-center text-xs text-muted-foreground">
        {why ?? (
          <>
            Or press <kbd className="rounded border bg-muted px-1 font-sans text-[11px]">{HOTKEY_LABEL}</kbd> anywhere to start and stop.
            {prefs.minimize && " NovaScreen steps aside; a small bar keeps the timer."}
          </>
        )}
      </p>
    </div>
  );
}

// ---- the settings panel ------------------------------------------------------------------

function Row({ icon, title, hint, children, below }: { icon: React.ReactNode; title: string; hint?: string; children?: React.ReactNode; below?: React.ReactNode }) {
  return (
    <div className="space-y-2 border-b px-5 py-3.5 last:border-b-0">
      <div className="flex items-center gap-3">
        <span className="text-muted-foreground [&_svg]:size-[18px]">{icon}</span>
        <div className="min-w-0 flex-1">
          <div className="text-sm font-medium">{title}</div>
          {hint && <div className="truncate text-xs text-muted-foreground">{hint}</div>}
        </div>
        {children}
      </div>
      {below}
    </div>
  );
}

/** A small On / Off pill. */
function Pill({ on, onChange, label }: { on: boolean; onChange: (on: boolean) => void; label: string }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      aria-label={label}
      onClick={() => onChange(!on)}
      className={cn(
        "h-7 min-w-12 shrink-0 rounded-lg border px-2.5 text-xs font-semibold transition",
        on ? "border-primary/40 bg-primary/12 text-primary hover:bg-primary/20" : "bg-background text-muted-foreground hover:text-foreground",
      )}
    >
      {on ? "On" : "Off"}
    </button>
  );
}

function DeviceSelect({ label, device, options, onChange, defaultLabel, enabled = device !== null }: {
  label: string;
  device: string | null;
  options: string[];
  onChange: (device: string | null, enabled: boolean) => void;
  defaultLabel?: string;
  enabled?: boolean;
}) {
  const value = !enabled ? "off" : device === null ? "default" : `device:${device}`;
  return (
    <Select
      value={value}
      onValueChange={(v) => onChange(v.startsWith("device:") ? v.slice("device:".length) : null, v !== "off")}
    >
      <SelectTrigger aria-label={label} size="sm" className="ml-[30px] w-[calc(100%-30px)] min-w-0 [&>span]:truncate">
        <SelectValue />
      </SelectTrigger>
      <SelectContent position="popper" className="max-w-[calc(100vw-2rem)]">
        <SelectItem value="off">Off</SelectItem>
        {defaultLabel && <SelectItem value="default">{defaultLabel}</SelectItem>}
        {[...new Set(options)].map((o) => (
          <SelectItem key={o} value={`device:${o}`}>
            {o}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

function Panel({ onPick }: { onPick: () => void }) {
  const prefs = useRec((s) => s.prefs);
  const setPrefs = useRec((s) => s.setPrefs);
  const sources = useRec((s) => s.sources);
  const loading = useRec((s) => s.loading);
  const d = sources?.devices;
  const mics = d?.microphones ?? [];
  const cams = d?.cameras ?? [];
  const folder = prefs.folder ?? sources?.folder ?? null;
  const SourceIcon = prefs.mode === "area" ? Crop : prefs.mode === "window" ? AppWindow : MonitorIcon;

  return (
    <div className="flex flex-col">
      <div className="flex items-center justify-between px-5 pt-5 pb-2">
        <h2 className="text-sm font-semibold">Recording</h2>
        <Tooltip>
          <TooltipTrigger asChild>
            <Button variant="ghost" size="icon-sm" onClick={() => void loadSources()} disabled={loading} aria-label="Look again for screens, windows and devices">
              <RefreshCw className={cn(loading && "animate-spin")} />
            </Button>
          </TooltipTrigger>
          <TooltipContent>Look again for screens, windows and devices</TooltipContent>
        </Tooltip>
      </div>

      <Row icon={<SourceIcon />} title="Source">
        <Button variant="outline" size="sm" className="max-w-40 justify-between gap-1.5" onClick={onPick}>
          <span className="truncate">{sourceLabel(prefs, sources?.monitors ?? NO_MONITORS)}</span>
          <ChevronDown className="opacity-60" />
        </Button>
      </Row>

      <Row
        icon={prefs.systemAudio ? <Volume2 /> : <VolumeX />}
        title="System sound"
        below={<DeviceSelect
          label="System sound"
          device={prefs.systemAudioDevice}
          enabled={prefs.systemAudio}
          options={d?.speakers ?? []}
          defaultLabel={d?.speaker ? `Windows default (${d.speaker})` : "Windows default"}
          onChange={(systemAudioDevice, systemAudio) => setPrefs({ systemAudio, systemAudioDevice })}
        />}
      />

      <Row
        icon={prefs.microphone ? <Mic /> : <MicOff />}
        title="Microphone"
        hint={mics.length ? undefined : "No microphone found"}
        below={<DeviceSelect label="Microphone" device={prefs.microphone} options={mics} onChange={(microphone) => setPrefs({ microphone })} />}
      />

      <Row
        icon={prefs.camera ? <Camera /> : <CameraOff />}
        title="Camera"
        hint={cams.length ? (prefs.camera ? "Bottom-right of the video" : undefined) : "No camera found"}
        below={<DeviceSelect label="Camera" device={prefs.camera} options={cams} onChange={(camera) => setPrefs({ camera })} />}
      />

      <Row icon={<MousePointer2 />} title="Editable cursor" hint="Drawn smoothly later, any size or none">
        <Pill label="Editable cursor" on={prefs.drawCursor} onChange={(drawCursor) => setPrefs({ drawCursor })} />
      </Row>

      <Row icon={<Timer />} title="Countdown" hint="3, 2, 1 before it starts">
        <Pill label="Countdown" on={prefs.countdown} onChange={(countdown) => setPrefs({ countdown })} />
      </Row>

      <Row icon={<EyeOff />} title="Hide while recording" hint="A small bar keeps the timer and Stop">
        <Pill label="Hide while recording" on={prefs.minimize} onChange={(minimize) => setPrefs({ minimize })} />
      </Row>

      <Row icon={<Download />} title="Export when I stop" hint="With your export settings">
        <Pill label="Export when I stop" on={prefs.autoQueue} onChange={(autoQueue) => setPrefs({ autoQueue })} />
      </Row>

      <Row icon={<Film />} title="Frame rate" hint="60 for fast motion">
        <SegmentedControl
          label="Frame rate"
          options={[
            { value: "30", label: "30" },
            { value: "60", label: "60" },
          ]}
          value={String(prefs.fps)}
          onValueChange={(v) => setPrefs({ fps: Number(v) as 30 | 60 })}
        />
      </Row>

      <Row icon={<FolderOpen />} title="Recordings folder" hint={folder ?? "Choose a folder"}>
        <div className="flex gap-1">
          {folder && (
            <Button variant="ghost" size="sm" onClick={() => backend.openPath(folder).catch(fail)}>
              Open
            </Button>
          )}
          <Button
            variant="outline"
            size="sm"
            onClick={async () => {
              const f = await backend.pickFolder("Save recordings in").catch(fail);
              if (f) setPrefs({ folder: f });
            }}
          >
            Change
          </Button>
        </div>
      </Row>

      <div className="space-y-3 border-t px-5 py-4">
        <div className="flex items-center gap-2">
          <AudioLines className="size-4 text-primary" />
          <h3 className="text-sm font-medium">Voice</h3>
        </div>
        <p className="text-xs text-muted-foreground">Applied when you export. The recording keeps your microphone as it was.</p>
        <VoicePicker />
      </div>
    </div>
  );
}

// ---- the source picker -------------------------------------------------------------------

type Tab = "screens" | "windows";
type Choice = { kind: "screen"; index: number } | { kind: "window"; w: WindowInfo } | { kind: "area" };

function SourcePicker({ open, onOpenChange }: { open: boolean; onOpenChange: (o: boolean) => void }) {
  const monitors = useRec((s) => s.sources?.monitors ?? NO_MONITORS);
  const windows = useRec((s) => s.sources?.windows ?? NO_WINDOWS);
  const prefs = useRec((s) => s.prefs);
  const setPrefs = useRec((s) => s.setPrefs);
  const [tab, setTab] = useState<Tab>("screens");
  const [choice, setChoice] = useState<Choice | null>(null);
  const [q, setQ] = useState("");

  useEffect(() => {
    if (!open) return;
    setQ("");
    setTab(prefs.mode === "window" ? "windows" : "screens");
    setChoice(null);
    void refreshWindows();
    // Only when it opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  const selected = (c: Choice) =>
    choice
      ? JSON.stringify(c.kind === "window" ? c.w.hwnd : c) === JSON.stringify(choice.kind === "window" ? choice.w.hwnd : choice)
      : c.kind === "screen"
        ? prefs.mode === "screen" && (prefs.monitor ?? 0) === c.index
        : c.kind === "window"
          ? prefs.mode === "window" && prefs.window?.hwnd === c.w.hwnd
          : prefs.mode === "area";

  const confirm = (c: Choice | null = choice) => {
    if (!c) return onOpenChange(false);
    if (c.kind === "screen") setPrefs({ mode: "screen", monitor: c.index });
    else if (c.kind === "window") setPrefs({ mode: "window", window: { hwnd: c.w.hwnd, title: c.w.title, exe: c.w.exe } });
    onOpenChange(false);
    if (c.kind === "area") void pickArea();
  };

  const shown = windows.filter((w) => !q || `${w.title} ${w.exe}`.toLowerCase().includes(q.toLowerCase()));

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="flex max-h-[calc(100dvh-2rem)] w-[calc(100%-2rem)] min-w-0 flex-col gap-3 p-4 sm:max-w-3xl" aria-describedby={undefined}>
        <DialogTitle className="shrink-0 pr-10">Choose what to record</DialogTitle>
        <div className="grid shrink-0 grid-cols-2 gap-1 rounded-xl bg-muted p-1">
          {(["screens", "windows"] as const).map((t) => (
            <button
              key={t}
              type="button"
              onClick={() => {
                setTab(t);
                if (t !== tab) setChoice(null);
              }}
              className={cn("rounded-lg py-2 text-sm font-medium transition", tab === t ? "bg-background shadow-sm" : "text-muted-foreground hover:text-foreground")}
            >
              {t === "screens" ? `Screens (${monitors.length})` : `Windows (${windows.length})`}
            </button>
          ))}
        </div>

        {tab === "windows" && (
          <div className="relative shrink-0">
            <Search className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground" />
            <Input value={q} onChange={(e) => setQ(e.target.value)} aria-label="Search windows" placeholder="Search windows" className="pl-8" />
          </div>
        )}

        <div className="-mx-1 min-h-0 flex-1 overflow-y-auto px-1 [scrollbar-width:thin]">
          <div className="grid grid-cols-2 gap-3 pb-1 sm:grid-cols-3">
            {tab === "screens" ? (
              <>
                {monitors.map((m) => {
                  const c: Choice = { kind: "screen", index: m.index };
                  return (
                    <SourceCard
                      key={m.index}
                      src={{ monitor: m.index }}
                      title={`Screen ${m.index + 1}`}
                      hint={`${m.rect.width} × ${m.rect.height}${m.primary ? " · main" : ""}`}
                      on={selected(c)}
                      onClick={() => setChoice(c)}
                      onPick={() => confirm(c)}
                    />
                  );
                })}
                <button
                  type="button"
                  onClick={() => setChoice({ kind: "area" })}
                  onDoubleClick={() => confirm({ kind: "area" })}
                  className={cn(
                    "flex flex-col overflow-hidden rounded-xl border-2 bg-card text-left transition hover:border-primary/50",
                    selected({ kind: "area" }) ? "border-primary" : "border-transparent ring-1 ring-border",
                  )}
                >
                  <div className="grid aspect-video place-items-center bg-muted">
                    <div className="grid h-1/2 w-1/2 place-items-center rounded border-2 border-dashed border-primary/70 text-primary">
                      <Crop className="size-5" />
                    </div>
                  </div>
                  <CardLabel title="Select an area…" hint="Drag out part of a screen" on={selected({ kind: "area" })} />
                </button>
              </>
            ) : (
              shown.map((w) => {
                const c: Choice = { kind: "window", w };
                return (
                  <SourceCard
                    key={w.hwnd}
                    src={{ window: w.hwnd }}
                    title={w.title}
                    hint={w.minimized ? "Minimized, restored when recording" : w.exe || "unknown app"}
                    on={selected(c)}
                    onClick={() => setChoice(c)}
                    onPick={() => confirm(c)}
                  />
                );
              })
            )}
          </div>
          {tab === "windows" && !shown.length && <p className="p-8 text-center text-sm text-muted-foreground">No windows found.</p>}
        </div>

        <div className="flex shrink-0 justify-end gap-2">
          <Button variant="outline" onClick={() => onOpenChange(false)}>
            Cancel
          </Button>
          <Button disabled={!choice} onClick={() => confirm()}>
            Select
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}

function SourceCard({ src, title, hint, on, onClick, onPick }: { src: { monitor: number } | { window: string }; title: string; hint: string; on: boolean; onClick: () => void; onPick: () => void }) {
  const [pic, setPic] = useState<string | null | undefined>(undefined);
  const key = JSON.stringify(src);
  const load = useCallback(() => {
    void thumbnail(JSON.parse(key), 480).then(setPic);
  }, [key]);
  useEffect(load, [load]);
  const Fallback = "window" in src ? AppWindow : MonitorIcon;
  return (
    <button
      type="button"
      onClick={onClick}
      onDoubleClick={onPick}
      title={title}
      className={cn("flex min-w-0 flex-col overflow-hidden rounded-xl border-2 bg-card text-left transition hover:border-primary/50", on ? "border-primary" : "border-transparent ring-1 ring-border")}
    >
      <div className="relative grid aspect-video w-full place-items-center overflow-hidden bg-neutral-900">
        {pic ? (
          <img src={pic} alt="" className="absolute inset-0 size-full object-contain" draggable={false} />
        ) : pic === undefined ? (
          <Loader2 className="size-5 animate-spin text-white/40" />
        ) : (
          <Fallback className="size-7 text-white/40" />
        )}
      </div>
      <CardLabel title={title} hint={hint} on={on} />
    </button>
  );
}

function CardLabel({ title, hint, on }: { title: string; hint: string; on: boolean }) {
  return (
    <div className="flex min-w-0 items-center gap-2.5 px-3 py-2.5">
      <span className={cn("grid size-4 shrink-0 place-items-center rounded-full border", on ? "border-primary bg-primary text-primary-foreground" : "border-muted-foreground/40")}>
        {on && <Check className="size-3" strokeWidth={3} />}
      </span>
      <div className="min-w-0">
        <div className="truncate text-sm font-medium">{title}</div>
        <div className="truncate text-[11px] text-muted-foreground">{hint}</div>
      </div>
    </div>
  );
}

// ---- the last recording ------------------------------------------------------------------

function TakeCard() {
  const last = useRec((s) => s.last);
  if (!last) return null;
  return (
    <div className="flex w-full flex-wrap items-center gap-4 rounded-2xl border bg-card p-4 animate-in fade-in-0 slide-in-from-bottom-2">
      <div className="grid size-11 shrink-0 place-items-center rounded-xl bg-primary/10 text-primary">
        <Play className="size-5" />
      </div>
      <div className="min-w-0 flex-1">
        <div className="truncate text-sm font-medium selectable">{basename(last.path)}</div>
        <div className="text-xs text-muted-foreground">
          {duration(last.duration_s)} · {last.cursor ? "cursor logged for auto-zoom" : "no cursor log"}
          {last.warning && <span className="text-warning"> · {last.warning}</span>}
        </div>
      </div>
      <div className="flex gap-1.5">
        <Button variant="ghost" size="sm" onClick={() => backend.openPath(last.path).catch(fail)}>
          <Play /> Play
        </Button>
        <Button variant="ghost" size="sm" onClick={() => backend.reveal(last.path).catch(fail)}>
          <FolderOpen /> Show
        </Button>
        <Button variant="secondary" size="sm" onClick={() => void addPaths([last.path])}>
          <Upload /> Export
        </Button>
        <Button size="sm" onClick={() => void openInEditor(last.path)}>
          <Clapperboard /> Edit
        </Button>
      </div>
    </div>
  );
}

// ---- countdown -----------------------------------------------------------------------------

function Countdown() {
  const phase = useRec((s) => s.phase);
  const count = useRec((s) => s.count);
  if (phase !== "countdown") return null;
  return (
    <div className="fixed inset-0 z-50 grid place-items-center bg-background/80 backdrop-blur-sm">
      <div className="flex flex-col items-center gap-6">
        <div key={count} className="text-[9rem] leading-none font-semibold tabular-nums animate-in fade-in-0 zoom-in-90 duration-200">
          {count}
        </div>
        <Button variant="outline" onClick={cancelCountdown}>
          Cancel
        </Button>
      </div>
    </div>
  );
}

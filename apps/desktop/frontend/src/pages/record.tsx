// The built-in screen recorder: pick what to record (full screen, an area, a window), the
// devices on the right, then one big button. A take card shows the last recording.

import { useEffect, useMemo, useState } from "react";
import {
  AppWindow,
  Camera,
  CameraOff,
  Circle,
  Crop,
  FolderOpen,
  Upload,
  Loader2,
  Mic,
  MicOff,
  Monitor as MonitorIcon,
  Play,
  RefreshCw,
  Search,
  Square,
  Volume2,
  VolumeX,
  Clapperboard,
  AudioLines,
} from "lucide-react";

import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { ScrollArea } from "@/components/ui/scroll-area";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import SegmentedControl from "@/components/arc/segmented-control/segmented-control";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { VoicePicker } from "@/components/pickers";
import { PageHeader } from "@/components/bits";
import { backend } from "@/lib/backend";
import { basename, duration, size } from "@/lib/format";
import {
  HOTKEY_LABEL,
  blocker,
  cancelCountdown,
  loadSources,
  pickArea,
  refreshWindows,
  stopRecording,
  startRecording,
  useRec,
  type RecMode,
  type WindowInfo,
} from "@/lib/recorder";
import { addPaths, fail } from "@/lib/store";
import { openInEditor } from "@/lib/editor";
import { cn } from "@/lib/utils";
import type { Monitor } from "@/lib/types";

// Stable empties for store selectors (a new [] each time would re-render forever).
const NO_MONITORS: Monitor[] = [];
const NO_WINDOWS: WindowInfo[] = [];

export function RecordPage() {
  const sources = useRec((s) => s.sources);
  const loading = useRec((s) => s.loading);
  const phase = useRec((s) => s.phase);
  const [windowsOpen, setWindowsOpen] = useState(false);

  useEffect(() => {
    if (!useRec.getState().sources) void loadSources();
  }, []);

  const busy = phase !== "idle";

  return (
    <div className="flex min-w-0 flex-1 flex-col">
      <PageHeader title="Record" description="Record your screen, an area or a window, ready for auto-zoom">
        <Tooltip>
          <TooltipTrigger asChild>
            <Button variant="ghost" size="icon" onClick={() => void loadSources()} disabled={loading || busy} aria-label="Refresh screens and devices">
              <RefreshCw className={cn(loading && "animate-spin")} />
            </Button>
          </TooltipTrigger>
          <TooltipContent>Look again for screens, windows and devices</TooltipContent>
        </Tooltip>
      </PageHeader>
      <ScrollArea className="min-h-0 flex-1">
        <div className="mx-auto max-w-5xl space-y-5 p-6">
          <div className={cn("grid gap-5 rounded-2xl border bg-card p-5 lg:grid-cols-[1fr_17rem]", busy && "pointer-events-none opacity-60")}>
            <section className="min-w-0 space-y-4">
              <h2 className="text-sm text-muted-foreground">Choose what to record</h2>
              <ModeCards onWindow={() => setWindowsOpen(true)} />
              <ModeDetail onWindow={() => setWindowsOpen(true)} />
            </section>
            <section className="space-y-3 lg:border-l lg:pl-5">
              <h2 className="text-sm text-muted-foreground">Devices</h2>
              <Devices />
            </section>
          </div>

          <RecordBar />
          <Options />
          <VoiceCard />
          <TakeCard />
          {sources && !sources.nvenc && (
            <p className="text-xs text-muted-foreground">No NVIDIA encoder was found, so recordings use the CPU (x264). They look the same but use more CPU.</p>
          )}
        </div>
      </ScrollArea>
      <WindowPicker open={windowsOpen} onOpenChange={setWindowsOpen} />
      <Countdown />
    </div>
  );
}

// ---- mode cards ------------------------------------------------------------------------

/** Our own small illustrations: a soft gradient "desktop" with the mode drawn on top. */
function ModeArt({ mode }: { mode: RecMode }) {
  return (
    <div className="relative aspect-[16/9] w-full overflow-hidden rounded-lg bg-[linear-gradient(135deg,#1e3a8a_0%,#4338ca_45%,#7c3aed_100%)]">
      <div className="absolute -top-1/3 -left-1/4 size-3/4 rounded-full bg-sky-400/50 blur-2xl" />
      <div className="absolute -right-1/5 -bottom-1/2 size-3/4 rounded-full bg-fuchsia-400/40 blur-2xl" />
      {mode === "screen" && <div className="absolute inset-[8%] rounded-md border-2 border-white/80 shadow-[0_0_0_1px_rgba(0,0,0,.15)]" />}
      {mode === "area" && (
        <>
          <div className="absolute inset-0 bg-black/35" />
          <div className="absolute top-[22%] left-[28%] h-[52%] w-[44%] border-2 border-dashed border-cyan-300 bg-white/10 backdrop-brightness-150">
            {[
              "-top-1 -left-1",
              "-top-1 -right-1",
              "-bottom-1 -left-1",
              "-bottom-1 -right-1",
            ].map((c) => (
              <span key={c} className={cn("absolute size-1.5 bg-cyan-300", c)} />
            ))}
          </div>
        </>
      )}
      {mode === "window" && (
        <div className="absolute top-[18%] left-[20%] h-[64%] w-[60%] overflow-hidden rounded-md border border-white/40 bg-white/25 shadow-lg backdrop-blur-sm">
          <div className="flex h-[18%] items-center gap-1 bg-white/40 px-1.5">
            <span className="size-1 rounded-full bg-white" />
            <span className="size-1 rounded-full bg-white" />
            <span className="size-1 rounded-full bg-white" />
          </div>
        </div>
      )}
    </div>
  );
}

const MODES: { mode: RecMode; label: string; icon: React.ReactNode }[] = [
  { mode: "screen", label: "Full screen", icon: <MonitorIcon /> },
  { mode: "area", label: "Custom area", icon: <Crop /> },
  { mode: "window", label: "Window", icon: <AppWindow /> },
];

function ModeCards({ onWindow }: { onWindow: () => void }) {
  const mode = useRec((s) => s.prefs.mode);
  const setPrefs = useRec((s) => s.setPrefs);
  const choose = (m: RecMode) => {
    if (m === "area") void pickArea();
    else if (m === "window") {
      setPrefs({ mode: m });
      if (!useRec.getState().prefs.window) onWindow();
    } else setPrefs({ mode: m });
  };
  return (
    <div className="grid grid-cols-3 gap-3">
      {MODES.map((m) => (
        <button
          key={m.mode}
          type="button"
          onClick={() => choose(m.mode)}
          aria-pressed={mode === m.mode}
          className={cn(
            "group flex flex-col items-center gap-3 rounded-xl border bg-background/40 p-3 pb-3.5 text-sm font-medium transition outline-none hover:bg-accent/50 focus-visible:ring-3 focus-visible:ring-ring/50",
            mode === m.mode ? "border-primary ring-1 ring-primary" : "border-border",
          )}
        >
          <ModeArt mode={m.mode} />
          <span className="flex items-center gap-1.5 [&_svg]:size-4 [&_svg]:text-muted-foreground">
            {m.icon}
            {m.label}
          </span>
        </button>
      ))}
    </div>
  );
}

/** Under the cards: which monitor, which area, which window. */
function ModeDetail({ onWindow }: { onWindow: () => void }) {
  const prefs = useRec((s) => s.prefs);
  const monitors = useRec((s) => s.sources?.monitors ?? NO_MONITORS);
  const setPrefs = useRec((s) => s.setPrefs);

  if (prefs.mode === "window")
    return (
      <div className="flex items-center gap-3 rounded-xl border border-dashed p-3">
        <AppWindow className="size-5 shrink-0 text-muted-foreground" />
        <div className="min-w-0 flex-1 text-sm">
          {prefs.window ? (
            <>
              <div className="truncate font-medium">{prefs.window.title}</div>
              <div className="truncate text-xs text-muted-foreground">{prefs.window.exe}</div>
            </>
          ) : (
            <span className="text-muted-foreground">No window chosen</span>
          )}
        </div>
        <Button variant="outline" size="sm" onClick={onWindow}>
          {prefs.window ? "Change" : "Choose window"}
        </Button>
      </div>
    );

  if (prefs.mode === "area")
    return (
      <div className="flex items-center gap-3 rounded-xl border border-dashed p-3">
        <Crop className="size-5 shrink-0 text-muted-foreground" />
        <div className="min-w-0 flex-1 text-sm">
          {prefs.area ? (
            <>
              <span className="font-medium tabular-nums">
                {prefs.area.width} × {prefs.area.height}
              </span>
              <span className="text-muted-foreground"> on screen {prefs.area.monitor + 1}</span>
            </>
          ) : (
            <span className="text-muted-foreground">No area selected</span>
          )}
        </div>
        {monitors.length > 1 && (
          <Select
            value={String(prefs.area?.monitor ?? prefs.monitor ?? 0)}
            onValueChange={(v) => {
              setPrefs({ monitor: Number(v), area: null });
              void pickArea();
            }}
          >
            <SelectTrigger size="sm" className="w-32">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {monitors.map((m) => (
                <SelectItem key={m.index} value={String(m.index)}>
                  Screen {m.index + 1}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        )}
        <Button variant="outline" size="sm" onClick={() => void pickArea()}>
          {prefs.area ? "Select again" : "Select area"}
        </Button>
      </div>
    );

  if (monitors.length < 2)
    return monitors[0] ? (
      <p className="text-xs text-muted-foreground">
        Records the whole screen ({monitors[0].rect.width} × {monitors[0].rect.height}).
      </p>
    ) : null;
  return <MonitorMap value={prefs.monitor ?? 0} onChange={(i) => setPrefs({ monitor: i })} />;
}

/** The monitors laid out as they are arranged in Windows. */
function MonitorMap({ value, onChange }: { value: number; onChange: (i: number) => void }) {
  const monitors = useRec((s) => s.sources?.monitors ?? NO_MONITORS);
  const box = useMemo(() => {
    const l = Math.min(...monitors.map((m) => m.rect.left)),
      t = Math.min(...monitors.map((m) => m.rect.top));
    const r = Math.max(...monitors.map((m) => m.rect.left + m.rect.width)),
      b = Math.max(...monitors.map((m) => m.rect.top + m.rect.height));
    return { l, t, w: r - l, h: b - t };
  }, [monitors]);
  return (
    <div className="relative mx-auto h-28 w-full max-w-md" style={{ aspectRatio: `${box.w} / ${box.h}`, height: "auto", maxHeight: "8rem" }}>
      {monitors.map((m) => (
        <button
          key={m.index}
          type="button"
          onClick={() => onChange(m.index)}
          className={cn(
            "absolute grid place-items-center rounded-md border-2 text-xs font-medium transition",
            value === m.index ? "border-primary bg-primary/15 text-primary" : "border-border bg-muted/50 text-muted-foreground hover:bg-muted",
          )}
          style={{
            left: `${((m.rect.left - box.l) / box.w) * 100}%`,
            top: `${((m.rect.top - box.t) / box.h) * 100}%`,
            width: `calc(${(m.rect.width / box.w) * 100}% - 4px)`,
            height: `calc(${(m.rect.height / box.h) * 100}% - 4px)`,
          }}
        >
          <span>
            Screen {m.index + 1}
            {m.primary && <span className="block text-[10px] font-normal opacity-70">main</span>}
          </span>
        </button>
      ))}
    </div>
  );
}

// ---- devices ---------------------------------------------------------------------------

function DeviceRow({
  on,
  iconOn,
  iconOff,
  label,
  onToggle,
  children,
}: {
  on: boolean;
  iconOn: React.ReactNode;
  iconOff: React.ReactNode;
  label: string;
  onToggle: () => void;
  children: React.ReactNode;
}) {
  return (
    <div className="flex items-center gap-2">
      <Tooltip>
        <TooltipTrigger asChild>
          <button
            type="button"
            onClick={onToggle}
            aria-label={label}
            aria-pressed={on}
            className={cn(
              "relative grid size-9 shrink-0 place-items-center rounded-lg border transition [&_svg]:size-4",
              on ? "border-primary/40 bg-primary/10 text-primary" : "bg-muted/40 text-muted-foreground hover:text-foreground",
            )}
          >
            {on ? iconOn : iconOff}
            {on && <span className="absolute inset-x-2 -bottom-px h-0.5 rounded-full bg-primary" />}
          </button>
        </TooltipTrigger>
        <TooltipContent>{label}</TooltipContent>
      </Tooltip>
      <div className="min-w-0 flex-1">{children}</div>
    </div>
  );
}

function DeviceSelect({ value, options, onChange, none }: { value: string | null; options: string[]; onChange: (v: string | null) => void; none: string }) {
  return (
    <Select value={value ?? "__none"} onValueChange={(v) => onChange(v === "__none" ? null : v)}>
      <SelectTrigger className="w-full min-w-0 [&>span]:truncate">
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        <SelectItem value="__none">{none}</SelectItem>
        {options.map((o) => (
          <SelectItem key={o} value={o}>
            {o}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

function Devices() {
  const prefs = useRec((s) => s.prefs);
  const setPrefs = useRec((s) => s.setPrefs);
  const d = useRec((s) => s.sources?.devices);
  const mics = d?.microphones ?? [];
  const cams = d?.cameras ?? [];

  return (
    <div className="space-y-2.5">
      <DeviceRow
        on={!!prefs.camera}
        iconOn={<Camera />}
        iconOff={<CameraOff />}
        label={prefs.camera ? "Camera on (bottom-right of the video)" : "Camera off"}
        onToggle={() => setPrefs({ camera: prefs.camera ? null : (cams[0] ?? null) })}
      >
        <DeviceSelect value={prefs.camera} options={cams} onChange={(camera) => setPrefs({ camera })} none="No camera" />
      </DeviceRow>
      <DeviceRow
        on={!!prefs.microphone}
        iconOn={<Mic />}
        iconOff={<MicOff />}
        label={prefs.microphone ? "Microphone on" : "Microphone off"}
        onToggle={() => setPrefs({ microphone: prefs.microphone ? null : (mics[0] ?? null) })}
      >
        <DeviceSelect value={prefs.microphone} options={mics} onChange={(microphone) => setPrefs({ microphone })} none="No microphone" />
      </DeviceRow>
      <DeviceRow
        on={prefs.systemAudio}
        iconOn={<Volume2 />}
        iconOff={<VolumeX />}
        label={prefs.systemAudio ? "System sound on" : "System sound off"}
        onToggle={() => setPrefs({ systemAudio: !prefs.systemAudio })}
      >
        <Select value={prefs.systemAudio ? "on" : "off"} onValueChange={(v) => setPrefs({ systemAudio: v === "on" })}>
          <SelectTrigger className="w-full min-w-0 [&>span]:truncate">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="off">No system sound</SelectItem>
            <SelectItem value="on">{d?.speaker ? `${d.speaker}` : "System sound"}</SelectItem>
          </SelectContent>
        </Select>
      </DeviceRow>
      <p className="pt-1 text-xs leading-relaxed text-muted-foreground">System sound is what your speakers or headphones play: app sounds, videos, calls.</p>
    </div>
  );
}

// ---- the big button --------------------------------------------------------------------

function RecordBar() {
  const phase = useRec((s) => s.phase);
  const elapsed = useRec((s) => s.elapsed);
  const bytes = useRec((s) => s.bytes);
  const prefs = useRec((s) => s.prefs);
  const ready = useRec((s) => !!s.sources);
  const why = blocker(prefs);

  if (phase === "recording" || phase === "starting" || phase === "finishing")
    return (
      <div className="flex items-center gap-4 rounded-2xl border border-tiktok/30 bg-tiktok/5 p-4">
        <span className="relative flex size-3">
          <span className="absolute inset-0 animate-ping rounded-full bg-tiktok opacity-60" />
          <span className="relative size-3 rounded-full bg-tiktok" />
        </span>
        <div className="flex-1">
          <div className="text-2xl font-semibold tabular-nums">{duration(elapsed)}</div>
          <div className="text-xs text-muted-foreground">
            {phase === "finishing" ? "Saving the recording…" : phase === "starting" ? "Starting…" : `${size(bytes)} · press ${HOTKEY_LABEL} to stop from anywhere`}
          </div>
        </div>
        <Button size="lg" variant="destructive" onClick={() => void stopRecording()} disabled={phase === "finishing"}>
          {phase === "finishing" ? <Loader2 className="animate-spin" /> : <Square className="fill-current" />}
          {phase === "finishing" ? "Saving" : "Stop"}
        </Button>
      </div>
    );

  return (
    <div className="flex flex-wrap items-center gap-4 rounded-2xl border bg-card p-4">
      <div className="min-w-0 flex-1">
        <div className="text-sm font-medium">{why ?? summary(prefs)}</div>
        <div className="text-xs text-muted-foreground">
          Or press <kbd className="rounded border bg-muted px-1 font-sans text-[11px]">{HOTKEY_LABEL}</kbd> anywhere to start and stop
        </div>
      </div>
      <Button size="lg" className="h-11 gap-2 rounded-full bg-tiktok px-6 text-white hover:bg-tiktok/90" disabled={!!why || !ready || phase !== "idle"} onClick={() => void startRecording()}>
        <Circle className="fill-current" /> Start recording
      </Button>
    </div>
  );
}

function summary(p: ReturnType<typeof useRec.getState>["prefs"]): string {
  const what = p.mode === "screen" ? "the full screen" : p.mode === "area" ? "the selected area" : (p.window?.title ?? "a window");
  const with_ = [p.microphone && "microphone", p.systemAudio && "system sound", p.camera && "camera"].filter(Boolean);
  return `Records ${what}${with_.length ? ` with ${with_.join(", ").replace(/, ([^,]*)$/, " and $1")}` : ", no sound"} at ${p.fps} fps`;
}

// ---- options ---------------------------------------------------------------------------

function Options() {
  const prefs = useRec((s) => s.prefs);
  const setPrefs = useRec((s) => s.setPrefs);
  const defaultFolder = useRec((s) => s.sources?.folder ?? null);
  const folder = prefs.folder ?? defaultFolder;

  const row = (title: string, hint: string, control: React.ReactNode) => (
    <div className="flex items-center gap-4 py-2.5">
      <div className="min-w-0 flex-1">
        <div className="text-sm font-medium">{title}</div>
        <div className="text-xs text-muted-foreground">{hint}</div>
      </div>
      {control}
    </div>
  );

  return (
    <div className="divide-y rounded-2xl border bg-card px-5 py-1.5">
      {row(
        "Frame rate",
        "30 fps is smooth for tutorials and keeps files small; 60 fps for fast motion.",
        <SegmentedControl
          label="Frame rate"
          options={[
            { value: "30", label: "30" },
            { value: "60", label: "60" },
          ]}
          value={String(prefs.fps)}
          onValueChange={(v) => setPrefs({ fps: Number(v) as 30 | 60 })}
        />,
      )}
      {row(
        "Scaler draws the cursor",
        "Records without the cursor, then draws a smooth one in the size you pick in Look (or none). The saved file itself has no cursor.",
        <Switch checked={prefs.drawCursor} onCheckedChange={(drawCursor) => setPrefs({ drawCursor })} />,
      )}
      {row("Countdown", "3, 2, 1 before recording starts.", <Switch checked={prefs.countdown} onCheckedChange={(countdown) => setPrefs({ countdown })} />)}
      {row(
        "Hide Scaler while recording",
        "A small bar with the timer and Stop stays on top. It never shows in the recording.",
        <Switch checked={prefs.minimize} onCheckedChange={(minimize) => setPrefs({ minimize })} />,
      )}
      {row(
        "Export when I stop",
        "Process each new recording with your export settings straight away.",
        <Switch checked={prefs.autoQueue} onCheckedChange={(autoQueue) => setPrefs({ autoQueue })} />,
      )}
      {row(
        "Save recordings in",
        folder ?? "Choose a folder",
        <div className="flex gap-1.5">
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
            <FolderOpen /> Change
          </Button>
        </div>,
      )}
    </div>
  );
}

/** What happens to the microphone: the same settings as Export, here where you record. */
function VoiceCard() {
  return (
    <section className="space-y-3 rounded-2xl border bg-card p-5">
      <div className="flex items-center gap-2">
        <AudioLines className="size-4 text-primary" />
        <h2 className="text-sm font-medium">Voice</h2>
        <span className="ml-auto text-xs text-muted-foreground">Applied when you export. The recording keeps your microphone as it was.</span>
      </div>
      <VoicePicker />
    </section>
  );
}

// ---- the last recording ------------------------------------------------------------------

function TakeCard() {
  const last = useRec((s) => s.last);
  if (!last) return null;
  return (
    <div className="flex flex-wrap items-center gap-4 rounded-2xl border bg-card p-4 animate-in fade-in-0 slide-in-from-bottom-2">
      <div className="grid size-12 shrink-0 place-items-center rounded-xl bg-primary/10 text-primary">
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

// ---- window picker -----------------------------------------------------------------------

function WindowPicker({ open, onOpenChange }: { open: boolean; onOpenChange: (o: boolean) => void }) {
  const windows = useRec((s) => s.sources?.windows ?? NO_WINDOWS);
  const current = useRec((s) => s.prefs.window?.hwnd);
  const setPrefs = useRec((s) => s.setPrefs);
  const [q, setQ] = useState("");

  useEffect(() => {
    if (open) {
      setQ("");
      void refreshWindows();
    }
  }, [open]);

  const shown = windows.filter((w) => !q || `${w.title} ${w.exe}`.toLowerCase().includes(q.toLowerCase()));
  const choose = (w: WindowInfo) => {
    setPrefs({ mode: "window", window: { hwnd: w.hwnd, title: w.title, exe: w.exe } });
    onOpenChange(false);
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="min-w-0 sm:max-w-xl">
        <DialogHeader>
          <DialogTitle>Choose a window</DialogTitle>
          <DialogDescription>Only this window is recorded, even when others cover it.</DialogDescription>
        </DialogHeader>
        <div className="flex gap-2">
          <div className="relative flex-1">
            <Search className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground" />
            <Input value={q} onChange={(e) => setQ(e.target.value)} placeholder="Search windows" className="pl-8" autoFocus />
          </div>
          <Button variant="outline" size="icon" onClick={() => void refreshWindows()} aria-label="Refresh">
            <RefreshCw />
          </Button>
        </div>
        {/* A plain scroller: the scroll-area component's inner table lets long titles push the dialog wider. */}
        <div className="h-80 min-w-0 overflow-x-hidden overflow-y-auto rounded-lg border [scrollbar-width:thin]">
          <div className="p-1">
            {shown.map((w) => (
              <button
                key={w.hwnd}
                type="button"
                onClick={() => choose(w)}
                className={cn("flex w-full items-center gap-3 rounded-md px-3 py-2 text-left hover:bg-accent", current === w.hwnd && "bg-primary/10")}
              >
                <AppWindow className="size-4 shrink-0 text-muted-foreground" />
                <div className="min-w-0 flex-1">
                  <div className="truncate text-sm">{w.title}</div>
                  <div className="truncate text-xs text-muted-foreground">
                    {w.exe || "unknown app"}
                    {w.minimized && " · minimized, will be restored"}
                  </div>
                </div>
              </button>
            ))}
            {!shown.length && <p className="p-6 text-center text-sm text-muted-foreground">No windows found.</p>}
          </div>
        </div>
      </DialogContent>
    </Dialog>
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

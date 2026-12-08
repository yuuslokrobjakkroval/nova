// The editor: preview with the look and the camera applied, a floating transport bar, an
// inspector on the right and a timeline with zoom, cut and audio lanes. Modelled on
// openscreen's editor layout.

import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import {
  Check,
  ChevronsLeft,
  Clapperboard,
  Crosshair,
  FolderOpen,
  Loader2,
  Maximize2,
  MousePointer2,
  Pause,
  Play,
  Redo2,
  RotateCcw,
  Rewind,
  FastForward,
  Scissors,
  Trash2,
  Undo2,
  Upload,
  ZoomIn,
  ArrowLeftToLine,
  ArrowRightToLine,
} from "@/components/icons";

import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { Progress } from "@/components/ui/progress";
import { ScrollArea } from "@/components/ui/scroll-area";
import { Button as ArcButton } from "@/components/arc/button/button";
import SegmentedControl from "@/components/arc/segmented-control/segmented-control";
import { Slider } from "@/components/arc/slider/slider";
import { Slider as MiniSlider } from "@/components/ui/slider";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/arc/tabs/tabs";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { PlatformBadge } from "@/components/bits";
import { LookSection } from "@/components/look-section";
import { SettingsBody } from "@/components/settings-panel";
import { ZoomLookPicker } from "@/components/pickers";
import {
  MIN_ZOOM_S,
  addCutAt,
  addZoomAt,
  camAt,
  checkpoint,
  deleteSelected,
  exportEdited,
  flushSave,
  keptLength,
  mergedCuts,
  openInEditor,
  pickAndOpen,
  redo,
  resetZooms,
  setCuts,
  setView,
  settingsChanged,
  tiltAt,
  trimAt,
  undo,
  updateZoom,
  useEditor,
  viewAspect,
  type Span,
  type ZoomEdit,
} from "@/lib/editor";
import { CLICK_RGB, backdropCss } from "@/lib/look";
import { drawCursor, positionAt, shapeAt, unitFor } from "@/lib/pointer";
import { basename } from "@/lib/format";
import { useRec } from "@/lib/recorder";
import { useStore } from "@/lib/store";
import { cn } from "@/lib/utils";

// ---- playback -------------------------------------------------------------------------------

let video: HTMLVideoElement | null = null;

function clamp(v: number, lo: number, hi: number) {
  return Math.max(lo, Math.min(hi, v));
}

export function fmt(t: number): string {
  t = Math.max(0, t);
  const m = Math.floor(t / 60);
  return `${m}:${(t - m * 60).toFixed(1).padStart(4, "0")}`;
}

function seek(t: number) {
  const d = useEditor.getState().data;
  if (!d) return;
  t = clamp(t, 0, d.duration);
  if (video) video.currentTime = t;
  useEditor.setState({ time: t });
}

function togglePlay() {
  if (!video) return;
  if (video.paused) {
    const d = useEditor.getState().data;
    if (d && video.currentTime >= d.duration - 0.05) video.currentTime = 0;
    void video.play().catch(() => {});
  } else video.pause();
}

// ---- page -----------------------------------------------------------------------------------

export function EditPage() {
  const data = useEditor((s) => s.data);
  const loading = useEditor((s) => s.loading);
  useKeys();
  useSettingsFollow();

  useEffect(
    () => () => {
      video?.pause();
      void flushSave();
    },
    [],
  );

  if (!data) return <EmptyState loading={loading} />;
  return (
    <div className="flex min-w-0 flex-1 flex-col">
      <Header />
      <div className="flex min-h-0 flex-1">
        <div className="relative min-w-0 flex-1">
          <Preview />
          <Transport />
        </div>
        <Inspector />
      </div>
      <Timeline />
    </div>
  );
}

/** Zoom depth, window shape and cursor offset are shared settings: automatic zooms follow them. */
function useSettingsFollow() {
  const s = useStore((x) => x.settings);
  const key = `${s.zoom_auto}|${s.zoom_out_after}|${s.window_aspect}|${s.cursor_offset}|${s.zoom_look}`;
  const first = useRef(true);
  useEffect(() => {
    if (first.current) return void (first.current = false);
    void settingsChanged();
  }, [key]);
}

function useKeys() {
  useEffect(() => {
    const down = (e: KeyboardEvent) => {
      const st = useEditor.getState();
      if (!st.data) return;
      const el = e.target as HTMLElement | null;
      if (el && (el.closest("input, textarea, select, [contenteditable=true], [role=slider], [role=menu], [role=dialog]") || el.isContentEditable)) return;
      const mod = e.ctrlKey || e.metaKey;
      const step = e.shiftKey ? 1 : 1 / (st.data.fps || 30);
      const k = e.key;
      if (mod && (k === "z" || k === "Z")) e.shiftKey ? redo() : undo();
      else if (mod && (k === "y" || k === "Y")) redo();
      else if (mod) return;
      else if (k === " ") togglePlay();
      else if (k === "z" || k === "Z") addZoomAt(st.time);
      else if (k === "x" || k === "X") addCutAt(st.time);
      else if (k === "[") trimAt("start");
      else if (k === "]") trimAt("end");
      else if (k === "Delete" || k === "Backspace") deleteSelected();
      else if (k === "Escape") useEditor.setState({ selected: null });
      else if (k === "ArrowLeft") seek(st.time - step);
      else if (k === "ArrowRight") seek(st.time + step);
      else if (k === "Home") seek(0);
      else if (k === "End") seek(st.data.duration);
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", down);
    return () => window.removeEventListener("keydown", down);
  }, []);
}

// ---- empty state ----------------------------------------------------------------------------

function EmptyState({ loading }: { loading: string | null }) {
  const last = useRec((s) => s.last);
  const jobs = useStore((s) => s.jobs);
  const recent = useMemo(() => {
    const seen = new Set<string>();
    const out: string[] = [];
    if (last) (seen.add(last.path), out.push(last.path));
    for (const j of Object.values(jobs).sort((a, b) => b.added_at - a.added_at)) {
      if (!seen.has(j.input)) (seen.add(j.input), out.push(j.input));
      if (out.length >= 5) break;
    }
    return out;
  }, [last, jobs]);

  if (loading)
    return (
      <div className="grid flex-1 place-items-center">
        <div className="flex flex-col items-center gap-3 text-sm text-muted-foreground">
          <Loader2 className="size-6 animate-spin text-primary" />
          Opening {loading}…
        </div>
      </div>
    );

  return (
    <div className="grid flex-1 place-items-center p-8">
      <div className="flex w-full max-w-md flex-col items-center gap-5 text-center">
        <div className="grid size-16 place-items-center rounded-2xl bg-primary/12 text-primary">
          <Clapperboard className="size-8" />
        </div>
        <div className="space-y-1.5">
          <h1 className="text-xl font-semibold">Edit a recording</h1>
          <p className="text-sm text-muted-foreground">
            See the export before it is made. Move, resize or add zooms, cut out mistakes, trim the ends and change the look. Edits are saved next to the recording.
          </p>
        </div>
        <Button onClick={() => void pickAndOpen()}>
          <FolderOpen /> Open a recording
        </Button>
        {recent.length > 0 && (
          <div className="w-full space-y-1.5 pt-2 text-left">
            <div className="px-1 text-xs font-medium text-muted-foreground">Recent</div>
            {recent.map((p) => (
              <button
                key={p}
                type="button"
                onClick={() => void openInEditor(p)}
                className="flex w-full items-center gap-3 rounded-lg border bg-card px-3 py-2 text-left text-sm transition hover:border-primary/50 hover:bg-primary/5"
              >
                <Play className="size-4 shrink-0 text-primary" />
                <span className="min-w-0 flex-1 truncate">{basename(p)}</span>
              </button>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}

// ---- header ---------------------------------------------------------------------------------

function Header() {
  const data = useEditor((s) => s.data)!;
  const saved = useEditor((s) => s.saved);
  const manual = useEditor((s) => s.manual);
  const view = useEditor((s) => s.view);
  const presets = useStore((s) => s.settings.presets);

  return (
    <header className="flex h-14 shrink-0 items-center gap-3 border-b px-4">
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-2">
          <h1 className="truncate text-sm font-semibold selectable" title={data.path}>
            {basename(data.path)}
          </h1>
          <span className={cn("rounded-full px-2 py-0.5 text-[11px] font-medium", manual ? "bg-primary/12 text-primary" : "bg-muted text-muted-foreground")}>
            {manual ? "Edited zooms" : data.has_cursor ? "Auto zooms" : "No cursor log"}
          </span>
        </div>
        <div className="flex items-center gap-1.5 text-xs text-muted-foreground">
          <span>
            {data.width}×{data.height} · {Math.round(data.fps)} fps · {fmt(data.duration)}
          </span>
          <span>·</span>
          {saved === "saved" ? (
            <span className="inline-flex items-center gap-1">
              <Check className="size-3" /> Saved
            </span>
          ) : saved === "error" ? (
            <span className="text-destructive">Not saved</span>
          ) : (
            <span>Saving…</span>
          )}
        </div>
      </div>

      <SegmentedControl
        label="Preview shape"
        options={[
          { value: "9:16", label: "9:16" },
          { value: "16:9", label: "16:9" },
        ]}
        value={view}
        onValueChange={(v) => setView(v as typeof view)}
      />
      <Button variant="ghost" size="sm" onClick={() => void pickAndOpen()}>
        <FolderOpen /> Open
      </Button>
      <ArcButton size="sm" onClick={() => void exportEdited()} disabled={!presets.length}>
        <Upload className="size-4" /> Export
        <span className="ml-1 flex gap-0.5">
          {presets.map((p) => (
            <PlatformBadge key={p} p={p} className="h-4 bg-primary-foreground/15 px-1 text-[10px] text-primary-foreground" />
          ))}
        </span>
      </ArcButton>
    </header>
  );
}

// ---- preview --------------------------------------------------------------------------------

/** `aspect`-shaped rectangle that fits in w × h. */
function fit(w: number, h: number, aspect: number): [number, number] {
  return w / h > aspect ? [h * aspect, h] : [w, w / aspect];
}

function Preview() {
  const data = useEditor((s) => s.data)!;
  const src = useEditor((s) => s.src);
  const proxy = useEditor((s) => s.proxy);
  const view = useEditor((s) => s.view);
  const playing = useEditor((s) => s.playing);
  const selected = useEditor((s) => s.selected);
  const look = useStore((s) => s.settings);
  // Re-run the layout when the window shape changes.
  useStore((s) => s.settings.window_aspect);

  const boxRef = useRef<HTMLDivElement>(null);
  const fgRef = useRef<HTMLDivElement>(null);
  const vidRef = useRef<HTMLVideoElement>(null);
  const ringRef = useRef<HTMLCanvasElement>(null);
  const picRef = useRef<HTMLCanvasElement>(null);
  const blurRef = useRef<HTMLCanvasElement>(null);
  const [box, setBox] = useState({ w: 0, h: 0 });

  useLayoutEffect(() => {
    const el = boxRef.current!;
    const ro = new ResizeObserver(() => setBox({ w: el.clientWidth, h: el.clientHeight }));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // Frame and the recording's box inside it (style.rs Layout::new).
  const frameAspect = view === "9:16" ? 9 / 16 : 16 / 9;
  const [W, H] = fit(Math.max(10, box.w - 48), Math.max(10, box.h - 104), frameAspect);
  const aspect = viewAspect(view, data);
  const pad = look.padding > 0 ? look.padding * Math.min(W, H) : 0;
  const [fw, fh] = fit(W - 2 * pad, H - 2 * pad, aspect);
  const radius = look.corners * Math.min(fw, fh);
  const srcAspect = data.width / data.height;
  const zoomSel = selected?.kind === "zoom" ? selected.i : null;
  /** Paused with a zoom selected: show the whole recording and the zoom's box on it. */
  const whole = !playing && zoomSel !== null;
  const [wholeW, wholeH] = fit(fw, fh, srcAspect);

  const liveNow = {
    fw,
    fh,
    whole,
    wholeW,
    wholeH,
    aspect,
    rings: look.click_rings,
    effect: look.click_effect,
    rgb: CLICK_RGB[look.click_color].join(","),
    cursorUnit: data.cursor_drawn ? unitFor(look.cursor_size, data.height) : null,
    blur: look.backdrop === "blur",
    lean: look.zoom_look === "3d",
  };
  const live = useRef(liveNow);
  live.current = liveNow;

  useEffect(() => {
    video = vidRef.current;
    return () => {
      if (video === vidRef.current) video = null;
    };
  }, [src]);

  // Per frame: playhead, skipping cuts, the camera, click rings and the blurred backdrop.
  useEffect(() => {
    let raf = 0;
    let n = 0;
    // The time of the video frame on screen. While playing, `currentTime` runs ahead of the
    // picture (the frame being shown was decoded and picked earlier, and late frames at
    // 1440p60 make it worse), so a cursor drawn at `currentTime` leads the recording.
    // requestVideoFrameCallback says which frame is composited with this paint.
    let shown: { v: HTMLVideoElement; media: number } | null = null;
    let watched: HTMLVideoElement | null = null;
    const onFrame = (v: HTMLVideoElement) => {
      const cb = (_now: number, md: VideoFrameCallbackMetadata) => {
        if (watched !== v) return;
        shown = { v, media: md.mediaTime };
        v.requestVideoFrameCallback(cb);
      };
      v.requestVideoFrameCallback(cb);
    };
    const tick = () => {
      raf = requestAnimationFrame(tick);
      const v = vidRef.current;
      const st = useEditor.getState();
      const d = st.data;
      if (!v || !d) return;
      if (watched !== v && "requestVideoFrameCallback" in v) {
        watched = v;
        shown = null;
        onFrame(v);
      }
      const L = live.current;
      let t = v.currentTime;
      // Playing: draw for the frame on screen (unless it is stale, e.g. just after a seek).
      if (!v.paused && !v.seeking && shown?.v === v && Math.abs(shown.media - t) < 0.25) t = shown.media;
      if (!v.paused) {
        for (const c of mergedCuts(st.cuts, d.duration)) {
          if (t >= c.start - 0.001 && t < c.end - 0.03) {
            if (c.end >= d.duration - 0.05) {
              v.pause();
              t = c.start;
            } else t = c.end;
            v.currentTime = t;
            break;
          }
        }
      }
      if (Math.abs(t - st.time) > 1e-4) useEditor.setState({ time: t });

      // The camera: which part of the recording fills the box.
      let box: Partial<CSSStyleDeclaration>;
      if (L.whole) {
        box = { left: `${(L.fw - L.wholeW) / 2}px`, top: `${(L.fh - L.wholeH) / 2}px`, width: `${L.wholeW}px`, height: `${L.wholeH}px` };
      } else {
        const [cx, cy, cw, ch] = camAt(st.cams, t);
        box = { left: `${(-cx / cw) * L.fw}px`, top: `${(-cy / ch) * L.fh}px`, width: `${L.fw / cw}px`, height: `${L.fh / ch}px` };
      }
      Object.assign(v.style, box);

      // The picture: the video element itself is invisible. WebView2 shows video through
      // its own path (often a hardware overlay) that reaches the screen later than the
      // canvases, so the drawn cursor ran ahead of the recording. Painting the frame on a
      // canvas in this tick puts the picture and the cursor on screen together.
      const pc = picRef.current;
      if (pc && v.readyState >= 2 && v.videoWidth > 0) {
        if (pc.width !== v.videoWidth || pc.height !== v.videoHeight) Object.assign(pc, { width: v.videoWidth, height: v.videoHeight });
        Object.assign(pc.style, box);
        pc.getContext("2d", { alpha: false })!.drawImage(v, 0, 0);
      }

      // 3D zoom: lean the recording toward where the camera looks (render.rs does the same).
      const fg = fgRef.current;
      if (fg) {
        const tl = L.lean && !L.whole ? tiltAt(camAt(st.cams, t), L.aspect, d) : null;
        fg.style.transform =
          tl && tl.amount > 0.001
            ? `scale(${1 - 0.05 * tl.amount}) perspective(${1.8 * Math.max(L.fw, L.fh)}px) rotateX(${tl.rx}deg) rotateY(${-tl.ry}deg)`
            : "";
      }

      const rc = ringRef.current;
      if (rc) {
        const dpr = window.devicePixelRatio || 1;
        const [w, h] = [Math.round(L.fw * dpr), Math.round(L.fh * dpr)];
        if (rc.width !== w || rc.height !== h) Object.assign(rc, { width: w, height: h });
        const g = rc.getContext("2d")!;
        g.clearRect(0, 0, w, h);
        if (L.rings && !L.whole) {
          const [cx, cy, cw, ch] = camAt(st.cams, t);
          // Same shapes as zoom.rs click_rings: ripple adds a fainter ring 140 ms later.
          const shapes = L.effect === "ripple" ? [[0, 0.95], [0.14, 0.6]] : [[0, 0.95]];
          const scale = Math.min(w, h) * (1 / Math.max(cw, 0.2)) ** 0.5;
          for (const [ct, x, y] of d.clicks) {
            const px = ((x - cx) / cw) * w,
              py = ((y - cy) / ch) * h;
            for (const [delay, a] of shapes) {
              const age = t - ct - delay;
              if (age < 0 || age > 0.55) continue;
              const p = age / 0.55;
              const grow = 1 - (1 - p) ** 3;
              g.beginPath();
              if (L.effect === "dot") {
                g.arc(px, py, (0.012 + 0.006 * grow) * scale, 0, Math.PI * 2);
                g.fillStyle = `rgba(${L.rgb},${0.7 * (1 - p)})`;
                g.fill();
                g.lineWidth = 1 * dpr;
                g.strokeStyle = `rgba(0,0,0,${0.25 * (1 - p)})`;
                g.stroke();
                continue;
              }
              g.arc(px, py, (0.018 + 0.05 * grow) * scale, 0, Math.PI * 2);
              g.fillStyle = `rgba(${L.rgb},${0.18 * a * (1 - p)})`;
              g.fill();
              g.lineWidth = 2.5 * dpr;
              g.strokeStyle = `rgba(${L.rgb},${a * (1 - p)})`;
              g.stroke();
            }
          }
        }
        // The drawn cursor (recordings made without one), through the camera like the rings.
        if (L.cursorUnit) {
          const shape = shapeAt(d.shapes, t);
          const at = positionAt(d.moves, t);
          if (at && shape !== 3) {
            const [cx, cy, cw, ch] = L.whole ? [0, 0, 1, 1] : camAt(st.cams, t);
            // The part of the canvas the recording covers (all of it unless showing the whole recording).
            const [ox, oy, vw, vh] = L.whole ? [((L.fw - L.wholeW) / 2) * dpr, ((L.fh - L.wholeH) / 2) * dpr, L.wholeW * dpr, L.wholeH * dpr] : [0, 0, w, h];
            const px = ox + ((at[0] - cx) / cw) * vw,
              py = oy + ((at[1] - cy) / ch) * vh;
            drawCursor(g, shape, px, py, (L.cursorUnit * vw) / (cw * d.width));
          }
        }
      }

      const bc = blurRef.current;
      if (bc && L.blur && n++ % 4 === 0 && v.readyState >= 2) bc.getContext("2d")!.drawImage(v, 0, 0, bc.width, bc.height);
    };
    raf = requestAnimationFrame(tick);
    return () => {
      cancelAnimationFrame(raf);
      watched = null;
    };
  }, []);

  const shadow = look.padding > 0 && look.shadow > 0 ? `0 ${H * 0.012}px ${H * (0.02 + look.shadow * 0.04)}px rgba(0,0,0,${0.2 + look.shadow * 0.5})` : undefined;

  return (
    <div ref={boxRef} className="absolute inset-0 grid place-items-center bg-[radial-gradient(circle_at_center,var(--color-muted)_0,transparent_70%)] pb-14">
      <div className="relative overflow-hidden rounded-md shadow-2xl ring-1 ring-white/10" style={{ width: W, height: H, background: backdropCss(look.backdrop) }}>
        {look.backdrop === "blur" && <canvas ref={blurRef} width={48} height={27} className="absolute inset-0 size-full scale-110 blur-xl brightness-75" />}
        <div
          ref={fgRef}
          className="absolute overflow-hidden bg-black"
          style={{ left: (W - fw) / 2, top: (H - fh) / 2, width: fw, height: fh, borderRadius: radius, boxShadow: shadow }}
        >
          {src && (
            <video
              ref={vidRef}
              src={src}
              preload="auto"
              playsInline
              className="absolute max-w-none opacity-0"
              onPlay={() => useEditor.setState({ playing: true })}
              onPause={() => useEditor.setState({ playing: false })}
              onLoadedMetadata={(e) => (e.currentTarget.currentTime = useEditor.getState().time)}
              onClick={() => !whole && togglePlay()}
            />
          )}
          {src && <canvas ref={picRef} className="pointer-events-none absolute max-w-none" />}
          <canvas ref={ringRef}className="pointer-events-none absolute inset-0 size-full" />
          {whole && zoomSel !== null && <ZoomBox i={zoomSel} rect={{ x: (fw - wholeW) / 2, y: (fh - wholeH) / 2, w: wholeW, h: wholeH }} aspect={aspect} srcAspect={srcAspect} />}
        </div>
        {proxy !== null && (
          <div className="absolute inset-0 grid place-items-center bg-black/60 p-6">
            <div className="w-full max-w-56 space-y-2 text-center text-xs text-white/80">
              <Loader2 className="mx-auto size-5 animate-spin" />
              <div>Making a preview copy ({data.codec.toUpperCase()} does not play here)…</div>
              <Progress value={proxy * 100} className="h-1" />
            </div>
          </div>
        )}
      </div>
      {whole && (
        <div className="pointer-events-none absolute top-3 left-1/2 flex -translate-x-1/2 items-center gap-1.5 rounded-full bg-card/90 px-3 py-1 text-xs text-muted-foreground shadow ring-1 ring-border backdrop-blur">
          <Crosshair className="size-3.5 text-primary" /> Drag the box to aim · scroll on it for depth · play to see the result
        </div>
      )}
    </div>
  );
}

/** The selected zoom's view on the whole recording: drag to aim, scroll to change depth. */
function ZoomBox({ i, rect, aspect, srcAspect }: { i: number; rect: { x: number; y: number; w: number; h: number }; aspect: number; srcAspect: number }) {
  const z = useEditor((s) => s.zooms[i]);
  if (!z) return null;
  // Widest view of the box's shape, then the zoom (zoom.rs camera_path).
  const [ow, oh] = aspect < srcAspect ? [aspect / srcAspect, 1] : [1, srcAspect / aspect];
  const w = ow / z.depth,
    h = oh / z.depth;
  const cx = clamp(z.x, w / 2, 1 - w / 2),
    cy = clamp(z.y, h / 2, 1 - h / 2);

  const aimFrom = (e: { clientX: number; clientY: number }, el: HTMLElement) => {
    const r = el.getBoundingClientRect();
    return { x: clamp((e.clientX - r.left) / r.width, 0, 1), y: clamp((e.clientY - r.top) / r.height, 0, 1) };
  };

  const down = (e: React.PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    const area = e.currentTarget;
    const inBox = (e.target as HTMLElement).dataset.box === "1";
    const start = aimFrom(e, area);
    const z0 = { x: cx, y: cy };
    checkpoint();
    if (!inBox) updateZoom(i, { x: start.x, y: start.y }, { checkpoint: false });
    const move = (ev: PointerEvent) => {
      const p = aimFrom(ev, area);
      updateZoom(i, inBox ? { x: clamp(z0.x + p.x - start.x, 0, 1), y: clamp(z0.y + p.y - start.y, 0, 1) } : { x: p.x, y: p.y }, { checkpoint: false });
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  const wheel = (e: React.WheelEvent) => {
    updateZoom(i, { depth: Math.round(clamp(z.depth - Math.sign(e.deltaY) * 0.1, 1.25, 3) * 100) / 100 });
  };

  return (
    <div className="absolute cursor-crosshair" style={{ left: rect.x, top: rect.y, width: rect.w, height: rect.h }} onPointerDown={down} onWheel={wheel}>
      <div
        data-box="1"
        className={cn("absolute cursor-move rounded-sm border-2 border-primary shadow-[0_0_0_9999px_rgba(0,0,0,0.5)]", z.follow && "border-dashed")}
        style={{ left: `${(cx - w / 2) * 100}%`, top: `${(cy - h / 2) * 100}%`, width: `${w * 100}%`, height: `${h * 100}%` }}
      >
        <span className="pointer-events-none absolute -top-6 left-0 rounded bg-primary px-1.5 py-0.5 text-[10px] font-semibold whitespace-nowrap text-primary-foreground">
          {z.depth.toFixed(2)}×{z.follow ? " · follows cursor" : ""}
        </span>
        <Crosshair className="pointer-events-none absolute top-1/2 left-1/2 size-4 -translate-1/2 text-primary" />
      </div>
    </div>
  );
}

// ---- transport ------------------------------------------------------------------------------

function Transport() {
  const time = useEditor((s) => s.time);
  const playing = useEditor((s) => s.playing);
  const data = useEditor((s) => s.data)!;
  const cuts = useEditor((s) => s.cuts);
  const kept = useMemo(() => keptLength(), [cuts, data]); // eslint-disable-line react-hooks/exhaustive-deps

  const icon = "size-8 rounded-full";
  return (
    <div className="absolute bottom-4 left-1/2 flex -translate-x-1/2 items-center gap-1 rounded-full border bg-card/90 px-2 py-1 shadow-lg backdrop-blur">
      <Button variant="ghost" size="icon" className={icon} onClick={() => seek(0)} aria-label="To start">
        <ChevronsLeft />
      </Button>
      <Button variant="ghost" size="icon" className={icon} onClick={() => seek(time - 5)} aria-label="Back 5 seconds">
        <Rewind />
      </Button>
      <Button size="icon" className="size-9 rounded-full" onClick={togglePlay} aria-label={playing ? "Pause" : "Play"}>
        {playing ? <Pause className="fill-current" /> : <Play className="fill-current" />}
      </Button>
      <Button variant="ghost" size="icon" className={icon} onClick={() => seek(time + 5)} aria-label="Forward 5 seconds">
        <FastForward />
      </Button>
      <div className="px-2 font-mono text-xs whitespace-nowrap tabular-nums">
        {fmt(time)} <span className="text-muted-foreground">/ {fmt(data.duration)}</span>
      </div>
      {kept < data.duration - 0.05 && (
        <Tooltip>
          <TooltipTrigger asChild>
            <div className="flex items-center gap-1 rounded-full bg-primary/12 px-2 py-0.5 font-mono text-[11px] text-primary tabular-nums">
              <Scissors className="size-3" /> {fmt(kept)}
            </div>
          </TooltipTrigger>
          <TooltipContent>Length after cuts (silences cut on export come on top)</TooltipContent>
        </Tooltip>
      )}
    </div>
  );
}

// ---- inspector ------------------------------------------------------------------------------

function Inspector() {
  return (
    <aside className="flex w-[320px] shrink-0 flex-col border-l bg-sidebar/40">
      <Tabs defaultValue="edit" className="flex min-h-0 flex-1 flex-col gap-0">
        <div className="border-b p-2">
          <TabsList className="w-full">
            <TabsTrigger value="edit">Edit</TabsTrigger>
            <TabsTrigger value="look">Look</TabsTrigger>
            <TabsTrigger value="export">Export</TabsTrigger>
          </TabsList>
        </div>
        <TabsContent value="edit" className="min-h-0 flex-1">
          <ScrollArea className="h-full">
            <EditTab />
          </ScrollArea>
        </TabsContent>
        <TabsContent value="look" className="min-h-0 flex-1">
          <ScrollArea className="h-full">
            <div className="p-4">
              <LookSection />
            </div>
          </ScrollArea>
        </TabsContent>
        <TabsContent value="export" className="flex min-h-0 flex-1 flex-col">
          <ScrollArea className="min-h-0 flex-1">
            <SettingsBody />
          </ScrollArea>
          <div className="border-t p-3">
            <ArcButton className="w-full" onClick={() => void exportEdited()}>
              <Upload className="size-4" /> Export with these edits
            </ArcButton>
          </div>
        </TabsContent>
      </Tabs>
    </aside>
  );
}

function Card({ title, children, actions }: { title: React.ReactNode; children: React.ReactNode; actions?: React.ReactNode }) {
  return (
    <div className="space-y-3 rounded-xl border bg-card p-3">
      <div className="flex items-center justify-between gap-2">
        <div className="text-sm font-medium">{title}</div>
        <div className="flex gap-1">{actions}</div>
      </div>
      {children}
    </div>
  );
}

function EditTab() {
  const data = useEditor((s) => s.data)!;
  const selected = useEditor((s) => s.selected);
  const zooms = useEditor((s) => s.zooms);
  const cuts = useEditor((s) => s.cuts);
  const manual = useEditor((s) => s.manual);
  const zoomAuto = useStore((s) => s.settings.zoom_auto);
  const zoomOutAfter = useStore((s) => s.settings.zoom_out_after);
  const windowAspect = useStore((s) => s.settings.window_aspect);
  const off = useStore((s) => s.settings.zoom_look === "off");
  const set = useStore((s) => s.setSettings);

  const z = selected?.kind === "zoom" ? zooms[selected.i] : undefined;
  const c = selected?.kind === "cut" ? cuts[selected.i] : undefined;

  return (
    <div className="space-y-3 p-3">
      {z && selected && (
        <Card
          title={
            <span className="flex items-center gap-2">
              <ZoomIn className="size-4 text-primary" /> Zoom {selected.i + 1} of {zooms.length}
            </span>
          }
          actions={
            <Button variant="ghost" size="icon-sm" onClick={deleteSelected} aria-label="Delete zoom">
              <Trash2 />
            </Button>
          }
        >
          <button type="button" className="font-mono text-xs text-muted-foreground tabular-nums hover:text-foreground" onClick={() => seek(z.start)}>
            {fmt(z.start)} → {fmt(z.end)} ({(z.end - z.start).toFixed(1)} s)
          </button>
          <Slider label="Depth" value={z.depth} min={1.25} max={3} step={0.05} format={(v) => `${v.toFixed(2)}×`} onValueChange={(depth) => updateZoom(selected.i, { depth })} />
          <SegmentedControl
            label="Camera"
            fullWidth
            options={[{ value: "hold", label: "Hold on a spot" }, ...(data.has_cursor ? [{ value: "follow", label: "Follow cursor" }] : [])]}
            value={z.follow ? "follow" : "hold"}
            onValueChange={(v) => updateZoom(selected.i, { follow: v === "follow" })}
          />
          <p className="text-xs text-muted-foreground">
            {z.follow ? "The camera pans with the cursor while zoomed." : "Pause and drag the box in the preview to choose the spot."}
          </p>
        </Card>
      )}

      {c && selected && (
        <Card
          title={
            <span className="flex items-center gap-2">
              <Scissors className="size-4 text-destructive" /> Cut
            </span>
          }
          actions={
            <Button variant="ghost" size="icon-sm" onClick={deleteSelected} aria-label="Delete cut">
              <Trash2 />
            </Button>
          }
        >
          <div className="font-mono text-xs text-muted-foreground tabular-nums">
            {fmt(c.start)} → {fmt(c.end)} ({(c.end - c.start).toFixed(1)} s left out)
          </div>
        </Card>
      )}

      <Card
        title="Zooms"
        actions={
          manual &&
          data.has_cursor && (
            <Button variant="ghost" size="xs" onClick={() => void resetZooms()}>
              <RotateCcw /> Automatic
            </Button>
          )
        }
      >
        <ZoomLookPicker />
        <div className={cn("space-y-3", off && "pointer-events-none opacity-50")}>
        <p className="text-xs text-muted-foreground">
          {!data.has_cursor
            ? "No cursor log for this recording, so no automatic zooms. Add them by hand."
            : manual
              ? `${zooms.length} zoom${zooms.length === 1 ? "" : "s"}, changed by hand.`
              : `${zooms.length} zoom${zooms.length === 1 ? "" : "s"} from your clicks. Change any of them and they become yours.`}
        </p>
        {!manual && data.has_cursor && (
          <Slider label="Automatic depth" value={Number(zoomAuto)} min={1.25} max={3} step={0.05} format={(v) => `${v.toFixed(1)}×`} onValueChange={(v) => set({ zoom_auto: v })} />
        )}
        {!manual && data.has_cursor && (
          <div className="flex items-center justify-between gap-3">
            <div className="min-w-0">
              <Label className="text-sm">Zoom out after</Label>
              <p className="text-xs text-muted-foreground">With no click for this long</p>
            </div>
            <SegmentedControl
              label="Zoom out after"
              options={[
                { value: "1.5", label: "1.5 s" },
                { value: "3", label: "3 s" },
              ]}
              value={String(Number(zoomOutAfter) || 1.5)}
              onValueChange={(v) => set({ zoom_out_after: Number(v) })}
            />
          </div>
        )}
        <div className="flex items-center justify-between gap-3">
          <Label className="text-sm">Window shape (9:16)</Label>
          <SegmentedControl
            label="Window shape"
            options={[
              { value: "1", label: "1:1" },
              { value: "1.3333", label: "4:3" },
              { value: "1.7778", label: "16:9" },
            ]}
            value={String(windowAspect)}
            onValueChange={(v) => set({ window_aspect: Number(v) })}
          />
        </div>
        <Button variant="outline" size="sm" className="w-full" onClick={() => addZoomAt(useEditor.getState().time)}>
          <ZoomIn /> Add zoom at playhead
        </Button>
        </div>
      </Card>

      <Card title="Trim and cut">
        <div className="grid grid-cols-2 gap-2">
          <Button variant="outline" size="sm" onClick={() => trimAt("start")}>
            <ArrowLeftToLine /> Trim start
          </Button>
          <Button variant="outline" size="sm" onClick={() => trimAt("end")}>
            <ArrowRightToLine /> Trim end
          </Button>
        </div>
        <Button variant="outline" size="sm" className="w-full" onClick={() => addCutAt(useEditor.getState().time)}>
          <Scissors /> Cut 1 s at playhead
        </Button>
        <p className="text-xs text-muted-foreground">Or drag on the cut lane of the timeline. Trims leave out everything before or after the playhead.</p>
      </Card>

      <div className="space-y-1 rounded-xl border border-dashed p-3 text-xs text-muted-foreground">
        {[
          ["Space", "Play / pause"],
          ["Z", "Zoom at playhead"],
          ["X", "Cut at playhead"],
          ["[  ]", "Trim start / end"],
          ["Del", "Delete selected"],
          ["← →", "Frame (Shift: 1 s)"],
          ["Ctrl Z", "Undo (Ctrl Shift Z: redo)"],
          ["Ctrl wheel", "Zoom the timeline"],
        ].map(([k, v]) => (
          <div key={k} className="flex justify-between gap-3">
            <kbd className="font-mono text-foreground/80">{k}</kbd>
            <span>{v}</span>
          </div>
        ))}
      </div>
    </div>
  );
}

// ---- timeline -------------------------------------------------------------------------------

const PAD = 14; // px before 0 s and after the end
const LANES = { ruler: 26, zoom: 40, cut: 30, audio: 44 };

/** Drag with the pointer; `move` gets the distance in px. A checkpoint is taken on the first move. */
function drag(e: React.PointerEvent, move: (dx: number, ev: PointerEvent) => void, end?: (moved: boolean) => void) {
  e.preventDefault();
  e.stopPropagation();
  const x0 = e.clientX;
  let moved = false;
  const mv = (ev: PointerEvent) => {
    if (!moved && Math.abs(ev.clientX - x0) < 3) return;
    if (!moved) checkpoint();
    moved = true;
    move(ev.clientX - x0, ev);
  };
  const up = () => {
    window.removeEventListener("pointermove", mv);
    window.removeEventListener("pointerup", up);
    end?.(moved);
  };
  window.addEventListener("pointermove", mv);
  window.addEventListener("pointerup", up);
}

function Timeline() {
  const data = useEditor((s) => s.data)!;
  const pps = useEditor((s) => s.pxPerSec);
  const cuts = useEditor((s) => s.cuts);
  const past = useEditor((s) => s.past.length);
  const future = useEditor((s) => s.future.length);
  const scrollRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const [vw, setVw] = useState(800);
  const [scroll, setScroll] = useState(0);

  const fitPps = Math.max(1, (vw - 2 * PAD) / Math.max(data.duration, 1));

  useLayoutEffect(() => {
    const el = scrollRef.current!;
    const ro = new ResizeObserver(() => setVw(el.clientWidth));
    ro.observe(el);
    setVw(el.clientWidth);
    return () => ro.disconnect();
  }, []);

  // Fit the whole recording when it opens, and keep it fitted while the window resizes.
  const fitted = useRef(true);
  useEffect(() => {
    fitted.current = true;
  }, [data.path]);
  useEffect(() => {
    if (fitted.current) useEditor.setState({ pxPerSec: fitPps });
  }, [fitPps]);
  useEffect(() => {
    fitted.current = Math.abs(pps - fitPps) < 0.01;
  }, [pps]); // eslint-disable-line react-hooks/exhaustive-deps

  // Ctrl + wheel zooms around the pointer; the wheel alone scrolls sideways.
  useEffect(() => {
    const el = scrollRef.current!;
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      const st = useEditor.getState();
      if (e.ctrlKey || e.metaKey) {
        const r = el.getBoundingClientRect();
        const x = e.clientX - r.left;
        const t = (el.scrollLeft + x - PAD) / st.pxPerSec;
        const min = Math.max(1, (el.clientWidth - 2 * PAD) / Math.max(st.data?.duration ?? 1, 1));
        const next = clamp(st.pxPerSec * Math.exp(-e.deltaY * 0.002), min, 600);
        useEditor.setState({ pxPerSec: next });
        requestAnimationFrame(() => (el.scrollLeft = t * next + PAD - x));
      } else el.scrollLeft += e.deltaY + e.deltaX;
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  }, []);

  const timeAt = (clientX: number) => {
    const r = contentRef.current!.getBoundingClientRect();
    return clamp((clientX - r.left - PAD) / useEditor.getState().pxPerSec, 0, data.duration);
  };

  const scrub = (e: React.PointerEvent) => {
    useEditor.setState({ selected: null });
    seek(timeAt(e.clientX));
    const move = (ev: PointerEvent) => seek(timeAt(ev.clientX));
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  const width = data.duration * pps + 2 * PAD;
  const merged = mergedCuts(cuts, data.duration);
  const removed = merged.reduce((a, c) => a + c.end - c.start, 0);
  const total = LANES.ruler + LANES.zoom + LANES.cut + LANES.audio;

  return (
    <div className="flex shrink-0 flex-col border-t bg-sidebar/30">
      <div className="flex h-10 items-center gap-1 border-b px-2">
        <ToolButton label="Add zoom (Z)" onClick={() => addZoomAt(useEditor.getState().time)}>
          <ZoomIn /> Zoom
        </ToolButton>
        <ToolButton label="Cut 1 s at the playhead (X)" onClick={() => addCutAt(useEditor.getState().time)}>
          <Scissors /> Cut
        </ToolButton>
        <ToolButton label="Trim start to playhead ([)" onClick={() => trimAt("start")}>
          <ArrowLeftToLine />
        </ToolButton>
        <ToolButton label="Trim end to playhead (])" onClick={() => trimAt("end")}>
          <ArrowRightToLine />
        </ToolButton>
        <div className="mx-1 h-5 w-px bg-border" />
        <ToolButton label="Undo (Ctrl Z)" onClick={undo} disabled={!past}>
          <Undo2 />
        </ToolButton>
        <ToolButton label="Redo (Ctrl Shift Z)" onClick={redo} disabled={!future}>
          <Redo2 />
        </ToolButton>
        <div className="flex-1" />
        {merged.length > 0 && (
          <span className="mr-2 text-xs text-muted-foreground">
            {merged.length} cut{merged.length > 1 ? "s" : ""} · −{fmt(removed)}
          </span>
        )}
        <div className="flex w-36 items-center gap-2">
          <ZoomIn className="size-3.5 text-muted-foreground" />
          <MiniSlider
            value={[Math.log(pps / fitPps)]}
            min={0}
            max={Math.max(0.1, Math.log(600 / fitPps))}
            step={0.01}
            onValueChange={([v]) => useEditor.setState({ pxPerSec: fitPps * Math.exp(v) })}
          />
        </div>
        <ToolButton label="Fit the whole recording" onClick={() => useEditor.setState({ pxPerSec: fitPps })}>
          <Maximize2 />
        </ToolButton>
      </div>

      <div className="flex">
        <div className="w-16 shrink-0 border-r text-[11px] text-muted-foreground">
          <div style={{ height: LANES.ruler }} />
          <LaneLabel h={LANES.zoom} icon={<ZoomIn className="size-3.5" />} text="Zoom" />
          <LaneLabel h={LANES.cut} icon={<Scissors className="size-3.5" />} text="Cut" />
          <LaneLabel h={LANES.audio} icon={<span className="text-[10px]">♪</span>} text="Audio" />
        </div>
        <div ref={scrollRef} className="relative min-w-0 flex-1 overflow-x-auto overflow-y-hidden pb-2" onScroll={(e) => setScroll(e.currentTarget.scrollLeft)}>
          <div ref={contentRef} className="relative" style={{ width, height: total }}>
            <Ruler pps={pps} duration={data.duration} clicks={data.clicks} onPointerDown={scrub} scroll={scroll} vw={vw} />
            <ZoomLane pps={pps} timeAt={timeAt} />
            <CutLane pps={pps} timeAt={timeAt} />
            <Waveform pps={pps} scroll={scroll} vw={vw} onPointerDown={scrub} />
            {/* Cut parts, across every lane. */}
            {merged.map((c, i) => (
              <div
                key={i}
                className="pointer-events-none absolute bg-[repeating-linear-gradient(135deg,transparent_0,transparent_5px,color-mix(in_oklab,var(--color-destructive)_22%,transparent)_5px,color-mix(in_oklab,var(--color-destructive)_22%,transparent)_10px)]"
                style={{ left: PAD + c.start * pps, width: (c.end - c.start) * pps, top: LANES.ruler, bottom: 0 }}
              />
            ))}
            <Playhead pps={pps} scrollRef={scrollRef} />
          </div>
        </div>
      </div>
    </div>
  );
}

function ToolButton({ label, children, ...props }: { label: string; children: React.ReactNode } & React.ComponentProps<typeof Button>) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button variant="ghost" size="sm" className="h-7 px-2 text-xs" aria-label={label} {...props}>
          {children}
        </Button>
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  );
}

function LaneLabel({ h, icon, text }: { h: number; icon: React.ReactNode; text: string }) {
  return (
    <div className="flex items-center gap-1.5 border-t border-border/50 px-2" style={{ height: h }}>
      {icon}
      {text}
    </div>
  );
}

const STEPS = [0.1, 0.25, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600];

function Ruler({
  pps,
  duration,
  clicks,
  onPointerDown,
  scroll,
  vw,
}: {
  pps: number;
  duration: number;
  clicks: [number, number, number][];
  onPointerDown: (e: React.PointerEvent) => void;
  scroll: number;
  vw: number;
}) {
  const step = STEPS.find((s) => s * pps >= 70) ?? 600;
  const first = Math.max(0, Math.floor((scroll - PAD) / pps / step) * step);
  const last = Math.min(duration, (scroll + vw) / pps);
  const ticks: number[] = [];
  for (let t = first; t <= last + 1e-6; t += step) ticks.push(Math.round(t * 1000) / 1000);
  const label = (t: number) => (step < 1 ? fmt(t) : `${Math.floor(t / 60)}:${String(Math.round(t % 60)).padStart(2, "0")}`);
  return (
    <div className="absolute inset-x-0 top-0 cursor-text select-none" style={{ height: LANES.ruler }} onPointerDown={onPointerDown}>
      {ticks.map((t) => (
        <div key={t} className="absolute top-0 h-full border-l border-border/70" style={{ left: PAD + t * pps }}>
          <span className="absolute top-1 left-1 font-mono text-[10px] text-muted-foreground tabular-nums">{label(t)}</span>
        </div>
      ))}
      {clicks.map(([t], i) => (
        <span key={i} className="absolute bottom-0.5 h-1.5 w-px bg-primary/80" style={{ left: PAD + t * pps }} />
      ))}
    </div>
  );
}

function Playhead({ pps, scrollRef }: { pps: number; scrollRef: React.RefObject<HTMLDivElement | null> }) {
  const time = useEditor((s) => s.time);
  const playing = useEditor((s) => s.playing);
  const x = PAD + time * pps;
  useEffect(() => {
    const el = scrollRef.current;
    if (!el || !playing) return;
    if (x < el.scrollLeft || x > el.scrollLeft + el.clientWidth - 40) el.scrollLeft = x - 40;
  }, [x, playing, scrollRef]);
  return (
    <div className="pointer-events-none absolute top-0 bottom-0 z-20 w-px bg-foreground" style={{ left: x }}>
      <div className="absolute -top-0.5 left-1/2 size-2.5 -translate-x-1/2 rotate-45 rounded-[2px] bg-foreground" />
    </div>
  );
}

function ZoomLane({ pps, timeAt }: { pps: number; timeAt: (x: number) => number }) {
  const zooms = useEditor((s) => s.zooms);
  const selected = useEditor((s) => s.selected);
  const duration = useEditor((s) => s.data!.duration);
  const off = useStore((s) => s.settings.zoom_look === "off");

  const grab = (e: React.PointerEvent, i: number, mode: "move" | "l" | "r") => {
    useEditor.setState({ selected: { kind: "zoom", i } });
    const list = useEditor.getState().zooms;
    const z0 = list[i];
    const prevEnd = Math.max(0, ...list.filter((_, j) => j !== i && list[j].end <= z0.start + 1e-6).map((z) => z.end));
    const nextStart = Math.min(duration, ...list.filter((_, j) => j !== i && list[j].start >= z0.end - 1e-6).map((z) => z.start));
    drag(
      e,
      (dx) => {
        const d = dx / useEditor.getState().pxPerSec;
        let patch: Partial<ZoomEdit>;
        if (mode === "move") {
          const len = z0.end - z0.start;
          const start = clamp(z0.start + d, prevEnd, nextStart - len);
          patch = { start, end: start + len };
        } else if (mode === "l") patch = { start: clamp(z0.start + d, prevEnd, z0.end - MIN_ZOOM_S) };
        else patch = { end: clamp(z0.end + d, z0.start + MIN_ZOOM_S, nextStart) };
        updateZoom(i, patch, { checkpoint: false });
      },
      (moved) => !moved && mode === "move" && seek(z0.start),
    );
  };

  return (
    <div
      className={cn("absolute inset-x-0 border-t border-border/50", off && "opacity-40 grayscale")}
      style={{ top: LANES.ruler, height: LANES.zoom }}
      onPointerDown={(e) => e.target === e.currentTarget && (useEditor.setState({ selected: null }), seek(timeAt(e.clientX)))}
      onDoubleClick={(e) => e.target === e.currentTarget && addZoomAt(timeAt(e.clientX))}
      title={off ? "Zoom is off: exports show the whole recording" : "Double-click to add a zoom"}
    >
      {zooms.map((z, i) => {
        const on = selected?.kind === "zoom" && selected.i === i;
        return (
          <div
            key={i}
            className={cn(
              "group absolute top-1.5 bottom-1.5 flex cursor-grab items-center overflow-hidden rounded-md border text-[11px] font-medium shadow-sm active:cursor-grabbing",
              on ? "z-10 border-primary bg-primary text-primary-foreground" : "border-primary/40 bg-primary/20 text-primary hover:bg-primary/30",
            )}
            style={{ left: PAD + z.start * pps, width: Math.max(4, (z.end - z.start) * pps) }}
            onPointerDown={(e) => grab(e, i, "move")}
          >
            <span className="pointer-events-none flex min-w-0 items-center gap-1 truncate px-2">
              {z.follow ? <MousePointer2 className="size-3 shrink-0" /> : <ZoomIn className="size-3 shrink-0" />}
              {z.depth.toFixed(1)}×
            </span>
            <span className="absolute inset-y-0 left-0 w-1.5 cursor-ew-resize bg-current opacity-0 group-hover:opacity-30" onPointerDown={(e) => grab(e, i, "l")} />
            <span className="absolute inset-y-0 right-0 w-1.5 cursor-ew-resize bg-current opacity-0 group-hover:opacity-30" onPointerDown={(e) => grab(e, i, "r")} />
          </div>
        );
      })}
    </div>
  );
}

function CutLane({ pps, timeAt }: { pps: number; timeAt: (x: number) => number }) {
  const cuts = useEditor((s) => s.cuts);
  const selected = useEditor((s) => s.selected);
  const duration = useEditor((s) => s.data!.duration);

  const update = (i: number, c: Span) => setCuts(useEditor.getState().cuts.map((x, j) => (j === i ? c : x)), { checkpoint: false });

  const grab = (e: React.PointerEvent, i: number, mode: "move" | "l" | "r") => {
    useEditor.setState({ selected: { kind: "cut", i } });
    const c0 = useEditor.getState().cuts[i];
    drag(
      e,
      (dx) => {
        const d = dx / useEditor.getState().pxPerSec;
        if (mode === "move") {
          const len = c0.end - c0.start;
          const start = clamp(c0.start + d, 0, duration - len);
          update(i, { start, end: start + len });
        } else if (mode === "l") update(i, { start: clamp(c0.start + d, 0, c0.end - 0.05), end: c0.end });
        else update(i, { start: c0.start, end: clamp(c0.end + d, c0.start + 0.05, duration) });
      },
      (moved) => !moved && mode === "move" && seek(c0.start),
    );
  };

  /** Drag on the empty lane draws a new cut. */
  const draw = (e: React.PointerEvent) => {
    if (e.target !== e.currentTarget) return;
    const t0 = timeAt(e.clientX);
    let i = -1;
    drag(
      e,
      (_dx, ev) => {
        const t = timeAt(ev.clientX);
        const c = { start: Math.min(t0, t), end: Math.max(t0, t) };
        const list = useEditor.getState().cuts;
        if (i < 0) {
          i = list.length;
          setCuts([...list, c], { checkpoint: false });
          useEditor.setState({ selected: { kind: "cut", i } });
        } else update(i, c);
      },
      (moved) => {
        if (!moved) {
          useEditor.setState({ selected: null });
          seek(t0);
        } else if (i >= 0) {
          const c = useEditor.getState().cuts[i];
          if (c && c.end - c.start < 0.05) setCuts(useEditor.getState().cuts.filter((_, j) => j !== i), { checkpoint: false });
        }
      },
    );
  };

  return (
    <div
      className="absolute inset-x-0 cursor-crosshair border-t border-border/50"
      style={{ top: LANES.ruler + LANES.zoom, height: LANES.cut }}
      onPointerDown={draw}
      title="Drag to cut a part out"
    >
      {cuts.map((c, i) => {
        const on = selected?.kind === "cut" && selected.i === i;
        return (
          <div
            key={i}
            className={cn(
              "group absolute top-1 bottom-1 z-10 flex cursor-grab items-center justify-center overflow-hidden rounded-md border text-destructive active:cursor-grabbing",
              on ? "border-destructive bg-destructive/35" : "border-destructive/50 bg-destructive/15 hover:bg-destructive/25",
            )}
            style={{ left: PAD + c.start * pps, width: Math.max(4, (c.end - c.start) * pps) }}
            onPointerDown={(e) => grab(e, i, "move")}
          >
            <Scissors className="pointer-events-none size-3" />
            <span className="absolute inset-y-0 left-0 w-1.5 cursor-ew-resize bg-current opacity-0 group-hover:opacity-40" onPointerDown={(e) => grab(e, i, "l")} />
            <span className="absolute inset-y-0 right-0 w-1.5 cursor-ew-resize bg-current opacity-0 group-hover:opacity-40" onPointerDown={(e) => grab(e, i, "r")} />
          </div>
        );
      })}
    </div>
  );
}

/** The audio, drawn only for the part in view (a canvas can not be as wide as an hour). */
function Waveform({ pps, scroll, vw, onPointerDown }: { pps: number; scroll: number; vw: number; onPointerDown: (e: React.PointerEvent) => void }) {
  const peaks = useEditor((s) => s.peaks);
  const hasAudio = useEditor((s) => s.data!.has_audio);
  const ref = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const c = ref.current;
    if (!c) return;
    const dpr = window.devicePixelRatio || 1;
    const h = LANES.audio - 8;
    c.width = Math.round(vw * dpr);
    c.height = Math.round(h * dpr);
    const g = c.getContext("2d")!;
    g.clearRect(0, 0, c.width, c.height);
    if (!peaks.length) return;
    g.fillStyle = getComputedStyle(c).color;
    const mid = c.height / 2;
    for (let px = 0; px < c.width; px += 2) {
      const t0 = (scroll + px / dpr - PAD) / pps,
        t1 = (scroll + (px + 2) / dpr - PAD) / pps;
      if (t1 < 0) continue;
      const a = Math.max(0, Math.floor(t0 / 0.02)),
        b = Math.min(peaks.length, Math.ceil(t1 / 0.02));
      if (a >= peaks.length) break;
      let m = 0;
      for (let k = a; k < Math.max(b, a + 1); k++) m = Math.max(m, peaks[k] ?? 0);
      const y = Math.max(1, (m / 255) * mid);
      g.fillRect(px, mid - y, 1.5 * dpr, y * 2);
    }
  }, [peaks, pps, scroll, vw]);

  return (
    <div
      className="absolute inset-x-0 border-t border-border/50"
      style={{ top: LANES.ruler + LANES.zoom + LANES.cut, height: LANES.audio }}
      onPointerDown={onPointerDown}
    >
      {hasAudio ? (
        <canvas ref={ref} className="absolute top-1 text-primary/60" style={{ left: scroll, width: vw, height: LANES.audio - 8 }} />
      ) : (
        <span className="absolute top-1/2 -translate-y-1/2 text-[11px] text-muted-foreground" style={{ left: scroll + 8 }}>
          No audio
        </span>
      )}
    </div>
  );
}


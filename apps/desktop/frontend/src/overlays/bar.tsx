// The launch bar (window "bar"): Scaler opens as this small floating bar at the bottom of
// the screen. Pick what to record and the devices, press REC; "Open Scaler" (or a finished
// recording) brings up the full app. Menus open upward and the window grows to fit them.

import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  AppWindow,
  Camera,
  CameraOff,
  Check,
  ChevronDown,
  Crop,
  GripVertical,
  Loader2,
  Maximize2,
  Mic,
  MicOff,
  Monitor,
  Volume2,
  VolumeX,
  X,
} from "@/components/icons";

import { on, errorText } from "@/lib/backend";
import { HOTKEY_LABEL, blocker, loadSources, pickArea, refreshWindows, startRecording, stopRecording, useRec } from "@/lib/recorder";
import { cn } from "@/lib/utils";

/** The bar's height (logical px) without a menu: bar_fit never goes below it (bar.rs H). */
const BAR_H = 84;

type MenuId = "app" | "source" | "camera" | "mic" | "system";

const bar = {
  openApp: (fullscreen: boolean) => invoke("bar_open_app", { fullscreen }),
  quit: () => invoke("bar_quit"),
  visible: (visible: boolean) => invoke("bar_visible", { visible }),
  fit: (height: number) => invoke("bar_fit", { height }),
};

export function LaunchBar() {
  const prefs = useRec((s) => s.prefs);
  const setPrefs = useRec((s) => s.setPrefs);
  const sources = useRec((s) => s.sources);
  const phase = useRec((s) => s.phase);
  const count = useRec((s) => s.count);
  const [menu, setMenu] = useState<{ id: MenuId; left: number } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const panelRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    void loadSources();
    const subs = [
      on("region-picked", (area) => {
        if (area) useRec.getState().setPrefs({ mode: "area", area, monitor: area.monitor });
      }),
      on("rec", (e) => {
        if (e.kind === "recording") useRec.setState({ phase: "recording" });
        else if (e.kind === "failed") {
          useRec.setState({ phase: "idle" });
          setError(e.error);
        }
      }),
    ];
    return () => subs.forEach((p) => void p.then((f) => f()));
  }, []);

  // Out of the way once recording starts (the small recording bar takes over).
  useEffect(() => {
    if (phase === "starting" || phase === "recording") void bar.visible(false);
    else if (phase === "idle") void bar.visible(true);
  }, [phase]);

  // Grow the window upward to fit an open menu (or the error line), shrink back after.
  useLayoutEffect(() => {
    const extra = (panelRef.current?.offsetHeight ?? 0) + (menu || error ? 10 : 0);
    void bar.fit(BAR_H + extra);
  }, [menu, error, sources]);

  useEffect(() => {
    if (!menu) return;
    const closeOnEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape") setMenu(null);
    };
    window.addEventListener("keydown", closeOnEscape);
    return () => window.removeEventListener("keydown", closeOnEscape);
  }, [menu]);

  const open = (id: MenuId) => (e: React.MouseEvent<HTMLElement>) => {
    setError(null);
    if (menu?.id === id) return setMenu(null);
    if (id === "source") void refreshWindows();
    setMenu({ id, left: e.currentTarget.offsetLeft });
  };
  const pick = (f: () => void) => () => {
    f();
    setMenu(null);
  };

  const rec = () => {
    setMenu(null);
    setError(null);
    if (phase === "countdown") return void stopRecording();
    const why = blocker(prefs);
    if (why) return setError(why);
    void startRecording().catch((e) => setError(errorText(e)));
  };

  const monitors = sources?.monitors ?? [];
  const devices = sources?.devices;
  const sourceLabel =
    prefs.mode === "area"
      ? prefs.area
        ? `Area ${prefs.area.width}×${prefs.area.height}`
        : "Select an area"
      : prefs.mode === "window"
        ? (prefs.window?.title ?? "Choose a window")
        : monitors.length > 1
          ? `Screen ${(prefs.monitor ?? 0) + 1}`
          : "Full screen";
  const SourceIcon = prefs.mode === "area" ? Crop : prefs.mode === "window" ? AppWindow : Monitor;
  const busy = phase !== "idle" && phase !== "countdown";

  return (
    <div className="flex h-screen w-screen flex-col justify-end p-2 text-white select-none">
      {menu && (
        <div
          ref={panelRef}
          className="mb-2.5 max-h-80 w-72 shrink-0 overflow-y-auto rounded-xl border border-white/10 bg-neutral-900/97 p-1.5 shadow-2xl"
          style={{ marginLeft: `clamp(0px, ${menu.left - 4}px, calc(100% - 18rem))` }}
        >
          {menu.id === "app" && (
            <MenuList>
              <MenuHead>Open Castwell</MenuHead>
              <MenuItem on={false} icon={<AppWindow />} onClick={pick(() => void bar.openApp(false).catch((e) => setError(errorText(e))))}>
                Windowed
              </MenuItem>
              <MenuItem on={false} icon={<Maximize2 />} onClick={pick(() => void bar.openApp(true).catch((e) => setError(errorText(e))))}>
                Fullscreen
                <span className="ml-auto text-xs text-white/60">Esc to exit</span>
              </MenuItem>
            </MenuList>
          )}
          {menu.id === "source" && (
            <MenuList>
              <MenuHead>Screens</MenuHead>
              {monitors.map((m) => (
                <MenuItem
                  key={m.index}
                  on={prefs.mode === "screen" && prefs.monitor === m.index}
                  icon={<Monitor />}
                  onClick={pick(() => setPrefs({ mode: "screen", monitor: m.index }))}
                >
                  Screen {m.index + 1}
                  <span className="ml-auto text-[11px] text-white/40">
                    {m.rect.width}×{m.rect.height}
                    {m.primary ? " · main" : ""}
                  </span>
                </MenuItem>
              ))}
              <MenuItem on={prefs.mode === "area"} icon={<Crop />} onClick={pick(() => void pickArea())}>
                Select an area…
              </MenuItem>
              <MenuHead>Windows</MenuHead>
              <div className="max-h-48 overflow-y-auto">
                {(sources?.windows ?? []).map((w) => (
                  <MenuItem
                    key={w.hwnd}
                    on={prefs.mode === "window" && prefs.window?.hwnd === w.hwnd}
                    icon={<AppWindow />}
                    onClick={pick(() => setPrefs({ mode: "window", window: { hwnd: w.hwnd, title: w.title, exe: w.exe } }))}
                  >
                    <span className="truncate">{w.title}</span>
                  </MenuItem>
                ))}
              </div>
            </MenuList>
          )}
          {menu.id === "camera" && (
            <MenuList>
              <MenuItem on={!prefs.camera} icon={<CameraOff />} onClick={pick(() => setPrefs({ camera: null }))}>
                No camera
              </MenuItem>
              {(devices?.cameras ?? []).map((c) => (
                <MenuItem key={c} on={prefs.camera === c} icon={<Camera />} onClick={pick(() => setPrefs({ camera: c }))}>
                  <span className="truncate">{c}</span>
                </MenuItem>
              ))}
            </MenuList>
          )}
          {menu.id === "mic" && (
            <MenuList>
              <MenuItem on={!prefs.microphone} icon={<MicOff />} onClick={pick(() => setPrefs({ microphone: null }))}>
                No microphone
              </MenuItem>
              {(devices?.microphones ?? []).map((m) => (
                <MenuItem key={m} on={prefs.microphone === m} icon={<Mic />} onClick={pick(() => setPrefs({ microphone: m }))}>
                  <span className="truncate">{m}</span>
                </MenuItem>
              ))}
            </MenuList>
          )}
          {menu.id === "system" && (
            <MenuList>
              <MenuItem on={!prefs.systemAudio} icon={<VolumeX />} onClick={pick(() => setPrefs({ systemAudio: false, systemAudioDevice: null }))}>
                No system sound
              </MenuItem>
              <MenuItem on={prefs.systemAudio && prefs.systemAudioDevice === null} icon={<Volume2 />} onClick={pick(() => setPrefs({ systemAudio: true, systemAudioDevice: null }))}>
                <span className="truncate" title={devices?.speaker ?? undefined}>Windows default</span>
              </MenuItem>
              {(devices?.speakers ?? []).map((speaker) => (
                <MenuItem key={speaker} on={prefs.systemAudio && prefs.systemAudioDevice === speaker} icon={<Volume2 />} onClick={pick(() => setPrefs({ systemAudio: true, systemAudioDevice: speaker }))}>
                  <span className="truncate" title={speaker}>{speaker}</span>
                </MenuItem>
              ))}
            </MenuList>
          )}
        </div>
      )}
      {error && !menu && (
        <div ref={panelRef} className="mx-auto mb-2.5 max-w-[90%] rounded-lg bg-red-500/90 px-3 py-1.5 text-xs font-medium shadow-lg">
          {error}
        </div>
      )}

      <div className="flex h-[68px] shrink-0 items-center gap-1 rounded-2xl border border-white/10 bg-neutral-900/95 px-2 shadow-2xl">
        <div data-tauri-drag-region className="grid h-full cursor-grab place-items-center px-0.5 text-white/35" title="Drag to move">
          <GripVertical className="pointer-events-none size-4" />
        </div>
        <IconButton title="Quit Castwell" onClick={() => void bar.quit()}>
          <X />
        </IconButton>
        <IconButton title="Open Castwell" expanded={menu?.id === "app"} onClick={open("app")}>
          <Maximize2 />
        </IconButton>
        <Divider />
        <Chip icon={<SourceIcon />} label={sourceLabel} active={menu?.id === "source"} onClick={open("source")} wide />
        <Chip
          icon={prefs.camera ? <Camera /> : <CameraOff />}
          label={prefs.camera ?? "No camera"}
          dim={!prefs.camera}
          active={menu?.id === "camera"}
          onClick={open("camera")}
        />
        <Chip
          icon={prefs.microphone ? <Mic /> : <MicOff />}
          label={prefs.microphone ?? "No microphone"}
          dim={!prefs.microphone}
          active={menu?.id === "mic"}
          onClick={open("mic")}
        />
        <Chip
          icon={prefs.systemAudio ? <Volume2 /> : <VolumeX />}
          label={prefs.systemAudio ? (prefs.systemAudioDevice ?? devices?.speaker ?? "System sound") : "No system sound"}
          dim={!prefs.systemAudio}
          active={menu?.id === "system"}
          onClick={open("system")}
        />
        <div className="flex-1" />
        <button
          type="button"
          onClick={rec}
          disabled={busy}
          title={phase === "countdown" ? "Cancel" : `Start recording (${HOTKEY_LABEL})`}
          className="relative grid size-12 shrink-0 place-items-center rounded-full bg-red-500 text-xs font-bold tracking-wide shadow-[0_0_0_4px_rgba(239,68,68,0.25)] transition hover:bg-red-600 disabled:opacity-60"
        >
          {busy ? <Loader2 className="size-5 animate-spin" /> : phase === "countdown" ? <span className="text-lg">{count}</span> : "REC"}
        </button>
      </div>
    </div>
  );
}

function IconButton({ title, onClick, children, expanded }: { title: string; onClick: (e: React.MouseEvent<HTMLButtonElement>) => void; children: ReactNode; expanded?: boolean }) {
  return (
    <button type="button" title={title} aria-label={title} aria-expanded={expanded} onClick={onClick} className="grid size-10 shrink-0 place-items-center rounded-xl text-white/70 transition hover:bg-white/10 hover:text-white [&_svg]:size-[18px]">
      {children}
    </button>
  );
}

function Divider() {
  return <div className="mx-1 h-8 w-px shrink-0 bg-white/10" />;
}

function Chip({ icon, label, dim, active, wide, onClick }: { icon: ReactNode; label: string; dim?: boolean; active?: boolean; wide?: boolean; onClick: (e: React.MouseEvent<HTMLButtonElement>) => void }) {
  return (
    <button
      type="button"
      onClick={onClick}
      title={label}
      aria-expanded={active}
      className={cn(
        "flex h-11 min-w-0 items-center gap-2 rounded-xl px-3 text-sm transition hover:bg-white/10 [&_svg]:size-4 [&_svg]:shrink-0",
        active && "bg-white/10",
        dim && "text-white/50",
        wide ? "max-w-48" : "max-w-40",
      )}
    >
      {icon}
      <span className="truncate">{label}</span>
      <ChevronDown className={cn("text-white/40 transition", active && "rotate-180")} />
    </button>
  );
}

function MenuList({ children }: { children: ReactNode }) {
  return <div className="flex flex-col">{children}</div>;
}

function MenuHead({ children }: { children: ReactNode }) {
  return <div className="px-2.5 pt-2 pb-1 text-[11px] font-medium tracking-wide text-white/40 uppercase">{children}</div>;
}

function MenuItem({ on, icon, onClick, children }: { on: boolean; icon: ReactNode; onClick: () => void; children: ReactNode }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={cn("flex w-full min-w-0 items-center gap-2.5 rounded-lg px-2.5 py-2 text-left text-sm transition hover:bg-white/10 [&_svg]:size-4 [&_svg]:shrink-0", on && "text-teal-300")}
    >
      {icon}
      {children}
      {on && <Check className="ml-1 text-teal-300" />}
    </button>
  );
}

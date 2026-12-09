// The floating recording bar (window "hud"): timer, size, clip marker, stop. Windows keeps it out of
// the recording (content protection), so it can sit on top of what is being recorded.

import { useEffect, useState } from "react";
import { GripVertical, Loader2, Square, Star } from "@/components/icons";

import { on } from "@/lib/backend";
import { duration, size } from "@/lib/format";
import { CLIP_HOTKEY_LABEL, HOTKEY_LABEL, rec } from "@/lib/recorder";
import { cn } from "@/lib/utils";

export function Hud() {
  const [elapsed, setElapsed] = useState(0);
  const [bytes, setBytes] = useState(0);
  const [finishing, setFinishing] = useState(false);
  const [marks, setMarks] = useState(0);
  const [flash, setFlash] = useState(false);

  useEffect(() => {
    const un = on("rec", (e) => {
      if (e.kind === "recording") {
        setElapsed(e.elapsed_s);
        setBytes(e.bytes);
        setMarks(e.marks ?? 0);
      } else if (e.kind === "marked") {
        setMarks(e.marks);
        setFlash(true);
        window.setTimeout(() => setFlash(false), 900);
      } else if (e.kind === "finishing") setFinishing(true);
    });
    return () => void un.then((f) => f());
  }, []);

  const stop = () => {
    setFinishing(true);
    void rec.stop();
  };

  return (
    <div className="flex h-screen w-screen items-center p-1.5">
      <div className="flex h-full w-full items-center gap-2 rounded-full border border-white/10 bg-neutral-900/95 pr-1.5 pl-1 text-white shadow-lg">
        <div data-tauri-drag-region className="grid h-full cursor-grab place-items-center px-1 text-white/40" title="Drag to move">
          <GripVertical className="pointer-events-none size-4" />
        </div>
        <span className="relative flex size-2.5">
          {!finishing && <span className="absolute inset-0 animate-ping rounded-full bg-red-500 opacity-70" />}
          <span className={cn("relative size-2.5 rounded-full", finishing ? "bg-white/40" : "bg-red-500")} />
        </span>
        <div data-tauri-drag-region className="flex min-w-0 flex-1 items-baseline gap-2">
          <span className="pointer-events-none text-[15px] font-semibold tabular-nums">{duration(elapsed)}</span>
          <span className="pointer-events-none truncate text-[11px] text-white/50 tabular-nums">{finishing ? "Saving…" : size(bytes)}</span>
        </div>
        <button
          type="button"
          onClick={() => void rec.mark()}
          disabled={finishing}
          title={`Clip the last moments (${CLIP_HOTKEY_LABEL})`}
          className={cn(
            "flex h-8 items-center gap-1 rounded-full px-2.5 text-xs font-semibold transition disabled:opacity-60",
            flash ? "bg-amber-400 text-neutral-900" : "bg-white/10 hover:bg-white/20",
          )}
        >
          <Star className={cn("size-3.5", marks > 0 && "fill-current")} />
          {marks > 0 ? marks : "Clip"}
        </button>
        <button
          type="button"
          onClick={stop}
          disabled={finishing}
          title={`Stop (${HOTKEY_LABEL})`}
          className="flex h-8 items-center gap-1.5 rounded-full bg-red-500 px-3 text-xs font-semibold transition hover:bg-red-600 disabled:opacity-60"
        >
          {finishing ? <Loader2 className="size-3.5 animate-spin" /> : <Square className="size-3 fill-current" />}
          Stop
        </button>
      </div>
    </div>
  );
}

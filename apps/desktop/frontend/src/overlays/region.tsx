// The area picker (window "region", covering one monitor): drag out the area to record.
// Enter or "Use this area" confirms, Esc cancels. Sizes are reported in physical pixels.

import { useEffect, useRef, useState } from "react";
import { Check, X } from "@/components/icons";

import { rec } from "@/lib/recorder";

interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

const monitor = (window as unknown as { __SCALER_MONITOR__?: number }).__SCALER_MONITOR__ ?? 0;

export function RegionPicker() {
  const [box, setBox] = useState<Box | null>(null);
  const start = useRef<{ x: number; y: number } | null>(null);
  const [dragging, setDragging] = useState(false);
  const dpr = window.devicePixelRatio || 1;

  const done = (b: Box | null) => {
    if (!b || b.w < 32 || b.h < 32) return void rec.regionDone(null);
    void rec.regionDone({
      monitor,
      x: Math.round(b.x * dpr),
      y: Math.round(b.y * dpr),
      width: Math.round(b.w * dpr),
      height: Math.round(b.h * dpr),
    });
  };

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") void rec.regionDone(null);
      if (e.key === "Enter") done(box);
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  });

  const down = (e: React.PointerEvent) => {
    if ((e.target as HTMLElement).closest("button")) return;
    (e.target as HTMLElement).setPointerCapture(e.pointerId);
    start.current = { x: e.clientX, y: e.clientY };
    setDragging(true);
    setBox({ x: e.clientX, y: e.clientY, w: 0, h: 0 });
  };
  const move = (e: React.PointerEvent) => {
    const s = start.current;
    if (!s) return;
    setBox({ x: Math.min(s.x, e.clientX), y: Math.min(s.y, e.clientY), w: Math.abs(e.clientX - s.x), h: Math.abs(e.clientY - s.y) });
  };
  const up = () => {
    start.current = null;
    setDragging(false);
  };

  const ok = box && box.w >= 32 && box.h >= 32;
  const below = box && box.y + box.h + 56 < window.innerHeight;

  return (
    <div className="fixed inset-0 cursor-crosshair select-none" onPointerDown={down} onPointerMove={move} onPointerUp={up}>
      {!box && <div className="absolute inset-0 bg-black/45" />}
      {!box && (
        <div className="pointer-events-none absolute inset-x-0 top-1/3 text-center text-white drop-shadow">
          <div className="text-2xl font-semibold">Drag to select the area to record</div>
          <div className="mt-1 text-sm text-white/70">Esc to cancel</div>
        </div>
      )}
      {box && (
        <>
          <div
            className="pointer-events-none absolute border-2 border-cyan-300 shadow-[0_0_0_9999px_rgba(0,0,0,0.45)]"
            style={{ left: box.x, top: box.y, width: box.w, height: box.h }}
          />
          <div
            className="pointer-events-none absolute rounded bg-black/75 px-1.5 py-0.5 text-xs font-medium text-white tabular-nums"
            style={{ left: box.x, top: Math.max(0, box.y - 24) }}
          >
            {Math.round(box.w * dpr)} × {Math.round(box.h * dpr)}
          </div>
          {ok && !dragging && (
            <div className="absolute flex gap-2" style={{ left: box.x + box.w, top: below ? box.y + box.h + 10 : box.y + box.h - 46, transform: "translateX(-100%)" }}>
              <button
                type="button"
                onClick={() => void rec.regionDone(null)}
                className="flex h-9 items-center gap-1.5 rounded-lg bg-neutral-900/90 px-3 text-sm text-white hover:bg-neutral-800"
              >
                <X className="size-4" /> Cancel
              </button>
              <button
                type="button"
                onClick={() => done(box)}
                className="flex h-9 items-center gap-1.5 rounded-lg bg-cyan-500 px-3 text-sm font-medium text-black hover:bg-cyan-400"
              >
                <Check className="size-4" /> Use this area
              </button>
            </div>
          )}
        </>
      )}
    </div>
  );
}

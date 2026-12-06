// The cursor Scaler draws, for the editor preview: the same arrow, text I-beam and hand as
// scaler-core pointer.rs (units are about one screen pixel at 100% Windows scaling).

import type { CursorSize } from "./store";

type Pt = [number, number];
interface Design {
  polys: Pt[][];
  lines: [Pt, Pt][];
  hot: Pt;
  /** Fill colour; the outline is the other one. */
  dark: boolean;
}

const ARROW: Design = {
  polys: [[[0, 0], [0, 16.5], [3.9, 12.8], [6.4, 18.6], [8.9, 17.5], [6.4, 11.8], [11.6, 11.8]]],
  lines: [],
  hot: [0, 0],
  dark: false,
};

const TEXT: Design = {
  polys: [
    [[3.85, 0.6], [5.15, 0.6], [5.15, 17.4], [3.85, 17.4]],
    [[1.2, 0], [7.8, 0], [7.8, 1.3], [1.2, 1.3]],
    [[1.2, 16.7], [7.8, 16.7], [7.8, 18], [1.2, 18]],
  ],
  lines: [],
  hot: [4.5, 9],
  dark: true,
};

const HAND: Design = {
  polys: [
    [
      [6, 1.6], [6.4, 0.5], [7.5, 0], [8.6, 0.5], [9, 1.6], [9, 9.4], [9.4, 8.6], [10.5, 8.2], [11.6, 8.6], [12, 9.6], [12, 10.2],
      [12.4, 9.5], [13.5, 9.1], [14.6, 9.5], [15, 10.5], [15, 11.2], [15.4, 10.5], [16.5, 10.2], [17.6, 10.6], [18, 11.6], [18, 17.2],
      [17.2, 20.2], [15.8, 22.4], [8.6, 22.4], [7.2, 20.4], [3, 16], [2.2, 14.6], [2.4, 13.4], [3.4, 12.8], [4.6, 13.1], [6, 14.6],
    ],
  ],
  lines: [
    [[9, 9.4], [9, 13]],
    [[12, 10.2], [12, 13.4]],
    [[15, 11.2], [15, 13.8]],
  ],
  hot: [7.5, 0.3],
  dark: false,
};

/** Shape codes in the cursor log: 0 arrow, 1 text, 2 hand, 3 hidden. */
const DESIGNS: Record<number, Design | null> = { 0: ARROW, 1: TEXT, 2: HAND, 3: null };

/** Units per source pixel row, like pointer.rs unit_for: null when the cursor is off. */
export function unitFor(size: CursorSize, srcH: number): number | null {
  const base = (srcH / 1080) * 1.15;
  return { off: null, normal: base, large: base * 1.5, xl: base * 2 }[size];
}

/** The shape at `t` seconds: the last change at or before it (the arrow before any). */
export function shapeAt(shapes: [number, number][], t: number): number {
  let lo = 0,
    hi = shapes.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (shapes[mid][0] <= t) lo = mid + 1;
    else hi = mid;
  }
  return lo === 0 ? 0 : shapes[lo - 1][1];
}

/** Where the cursor is at `t` (0..1 coordinates), between logged moves. */
export function positionAt(moves: [number, number, number][], t: number): [number, number] | null {
  if (!moves.length) return null;
  let lo = 0,
    hi = moves.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (moves[mid][0] <= t) lo = mid + 1;
    else hi = mid;
  }
  if (lo === 0) return [moves[0][1], moves[0][2]];
  if (lo === moves.length) return [moves[lo - 1][1], moves[lo - 1][2]];
  const [a, b] = [moves[lo - 1], moves[lo]];
  const f = Math.min(1, Math.max(0, (t - a[0]) / Math.max(b[0] - a[0], 1e-3)));
  return [a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f];
}

/** Draws `shape` with its hotspot at (x, y), `unit` canvas pixels per unit. */
export function drawCursor(g: CanvasRenderingContext2D, shape: number, x: number, y: number, unit: number) {
  const d = DESIGNS[shape];
  if (!d) return;
  const path = new Path2D();
  for (const p of d.polys) {
    p.forEach(([px, py], i) => (i ? path.lineTo(px, py) : path.moveTo(px, py)));
    path.closePath();
  }
  const [fill, edge] = d.dark ? ["#0f0f0f", "#f0f0f0"] : ["#ffffff", "#111111"];
  g.save();
  g.translate(x, y);
  g.scale(unit, unit);
  g.translate(-d.hot[0], -d.hot[1]);
  g.lineJoin = "round";
  // Shadow, then outline (stroke under the fill), fill and the hand's finger lines.
  g.shadowColor = "rgba(0,0,0,0.38)";
  g.shadowBlur = 2.6 * unit;
  g.shadowOffsetX = 0.7 * unit;
  g.shadowOffsetY = 1.4 * unit;
  g.lineWidth = 2.2;
  g.strokeStyle = edge;
  g.stroke(path);
  g.shadowColor = "transparent";
  g.fillStyle = fill;
  g.fill(path);
  if (d.lines.length) {
    g.beginPath();
    for (const [a, b] of d.lines) {
      g.moveTo(a[0], a[1]);
      g.lineTo(b[0], b[1]);
    }
    g.lineWidth = 0.8;
    g.strokeStyle = edge;
    g.stroke();
  }
  g.restore();
}

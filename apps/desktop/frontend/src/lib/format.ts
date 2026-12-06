import type { Platform } from "./types";

export const PLATFORMS: { id: Platform; name: string; hint: string }[] = [
  { id: "tiktok", name: "TikTok", hint: "9:16 vertical" },
  { id: "youtube", name: "YouTube", hint: "1440p, chapters" },
  { id: "discord", name: "Discord", hint: "fits the upload limit" },
];

export const platformName = (p: Platform) => PLATFORMS.find((x) => x.id === p)?.name ?? p;

export function duration(s: number): string {
  const t = Math.round(s || 0);
  const h = Math.floor(t / 3600), m = Math.floor((t % 3600) / 60), x = t % 60;
  return h ? `${h}:${String(m).padStart(2, "0")}:${String(x).padStart(2, "0")}` : `${m}:${String(x).padStart(2, "0")}`;
}

export function size(bytes: number): string {
  const mb = bytes / 1048576;
  return mb >= 1024 ? `${(mb / 1024).toFixed(2)} GB` : `${mb >= 100 ? mb.toFixed(0) : mb.toFixed(1)} MB`;
}

export const basename = (p: string) => p.split(/[\\/]/).pop() ?? p;
export const dirname = (p: string) => p.replace(/[\\/][^\\/]*$/, "");

/** "~40 s left" from how long the stage has taken so far. */
export function timeLeft(elapsedS: number, progress: number): string {
  if (progress < 0.03 || elapsedS < 4) return "";
  const left = (elapsedS * (1 - progress)) / progress;
  return left < 60 ? `~${Math.max(5, Math.round(left / 5) * 5)} s left` : `~${Math.round(left / 60)} min left`;
}

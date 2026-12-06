// Update-check state, kept apart from updater.ts so the store can import it without a cycle.

export type UpdatePhase = "idle" | "checking" | "latest" | "available" | "downloading" | "installing" | "error";

export interface UpdateInfo {
  phase: UpdatePhase;
  current: string;
  version: string | null;
  notes: string | null;
  date: string | null;
  downloaded: number;
  total: number | null;
  error: string | null;
  checkedAt: number | null;
}

export const NO_UPDATE: UpdateInfo = {
  phase: "idle",
  current: "",
  version: null,
  notes: null,
  date: null,
  downloaded: 0,
  total: null,
  error: null,
  checkedAt: null,
};

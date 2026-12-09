// The Library page's data (apps/desktop/src/library.rs): every recording, export and
// clip in the recordings folder, thumbnails, favorites (remembered here), delete.

import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { toast } from "sonner";
import { create } from "zustand";

import { errorText, on } from "./backend";
import { useRec } from "./recorder";

export type ItemKind = "recording" | "replay" | "export" | "clip" | "part";

export interface LibraryItem {
  path: string;
  name: string;
  kind: ItemKind;
  platform: "tiktok" | "youtube" | "discord" | null;
  number: number | null;
  source: string | null;
  bytes: number;
  modified: number;
  duration: number | null;
  width: number | null;
  height: number | null;
  edited: boolean;
  cursor: boolean;
}

interface Listing {
  folder: string;
  items: LibraryItem[];
  free: number | null;
  total: number | null;
}

export type Filter = "all" | "recordings" | "clips" | "exports" | "favorites";
export type Sort = "newest" | "oldest" | "longest" | "largest";

const FAV_KEY = "scaler.library.favorites";
const SORT_KEY = "scaler.library.sort";

interface LibraryStore {
  listing: Listing | null;
  loading: boolean;
  error: string | null;
  filter: Filter;
  query: string;
  sort: Sort;
  favorites: string[];
  /** Thumbnail URLs by path; null when the video has no readable picture. */
  thumbs: Record<string, string | null>;
}

function loadFavorites(): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(FAV_KEY) || "[]");
    return Array.isArray(v) ? v.filter((x) => typeof x === "string") : [];
  } catch {
    return [];
  }
}

export const useLibrary = create<LibraryStore>(() => ({
  listing: null,
  loading: false,
  error: null,
  filter: "all",
  query: "",
  sort: (localStorage.getItem(SORT_KEY) as Sort) || "newest",
  favorites: loadFavorites(),
  thumbs: {},
}));

export function setSort(sort: Sort) {
  localStorage.setItem(SORT_KEY, sort);
  useLibrary.setState({ sort });
}

export function toggleFavorite(path: string) {
  const favs = useLibrary.getState().favorites;
  const next = favs.includes(path) ? favs.filter((p) => p !== path) : [...favs, path];
  localStorage.setItem(FAV_KEY, JSON.stringify(next));
  useLibrary.setState({ favorites: next });
}

/** The folder the recorder saves to (null: Videos\Scaler, decided by the Rust side). */
const recFolder = () => useRec.getState().prefs.folder;

let pending: Promise<void> | null = null;
let again = false;

/** Read the folder again. Calls while one runs are folded into one more read after it. */
export function loadLibrary(): Promise<void> {
  if (pending) {
    again = true;
    return pending;
  }
  useLibrary.setState({ loading: true });
  pending = (async () => {
    try {
      const listing = await invoke<Listing>("library_list", { folder: recFolder() });
      useLibrary.setState({ listing, error: null });
    } catch (e) {
      useLibrary.setState({ error: errorText(e) });
    } finally {
      useLibrary.setState({ loading: false });
      pending = null;
      if (again) {
        again = false;
        void loadLibrary();
      }
    }
  })();
  return pending;
}

const asked = new Set<string>();

/** Make (or find) the item's thumbnail once; the card shows it when it arrives. */
export function wantThumb(item: LibraryItem) {
  const key = `${item.path}|${item.modified}`;
  if (asked.has(key)) return;
  asked.add(key);
  invoke<string>("library_thumb", { path: item.path, duration: item.duration }).then(
    (file) => useLibrary.setState((s) => ({ thumbs: { ...s.thumbs, [item.path]: `${convertFileSrc(file)}?v=${item.modified}` } })),
    () => useLibrary.setState((s) => ({ thumbs: { ...s.thumbs, [item.path]: null } })),
  );
}

/** Move items to the Recycle Bin and read the folder again. */
export async function trashItems(paths: string[]) {
  try {
    const n = await invoke<number>("library_trash", { paths });
    toast.success(`Moved ${n === 1 ? "1 video" : `${n} videos`} to the Recycle Bin`);
    const favs = useLibrary.getState().favorites.filter((p) => !paths.includes(p));
    localStorage.setItem(FAV_KEY, JSON.stringify(favs));
    useLibrary.setState({ favorites: favs });
  } catch (e) {
    toast.error(errorText(e));
  }
  await loadLibrary();
}

export function matches(item: LibraryItem, filter: Filter, favorites: string[]): boolean {
  switch (filter) {
    case "all":
      return true;
    case "recordings":
      return item.kind === "recording";
    case "clips":
      return item.kind === "clip" || item.kind === "replay";
    case "exports":
      return item.kind === "export" || item.kind === "part";
    case "favorites":
      return favorites.includes(item.path);
  }
}

/** Main window: read the folder again when a recording is saved or an export finishes. */
export function subscribeLibrary() {
  let timer: ReturnType<typeof setTimeout> | null = null;
  const soon = () => {
    if (timer) clearTimeout(timer);
    timer = setTimeout(() => void loadLibrary(), 400);
  };
  return [
    on("rec", (e) => {
      if (e.kind === "saved") soon();
    }),
    on("replay", (e) => {
      if (e.kind === "saved") soon();
    }),
    on("job", (j) => {
      if (j.state === "done" || j.state === "failed") soon();
    }),
  ];
}

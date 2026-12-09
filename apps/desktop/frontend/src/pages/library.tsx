// The Library: every recording, export and clip in the recordings folder as a grid of
// cards (thumbnail, length, size, when), with filters, search, sort, favorites and
// delete (to the Recycle Bin). Clicking a recording opens it in the editor.

import { useEffect, useMemo, useRef, useState } from "react";

import {
  ArrowDownWideNarrow,
  Clapperboard,
  Film,
  FolderOpen,
  FolderVideo,
  HardDrive,
  LayoutGrid,
  Loader2,
  MoreHorizontal,
  MousePointerClick,
  Pencil,
  Play,
  PlayCircle,
  RefreshCw,
  Scissors,
  Search,
  SlidersHorizontal,
  Square,
  Star,
  Trash2,
  Upload,
  CircleDot,
} from "@/components/icons";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { backend } from "@/lib/backend";
import { openInEditor } from "@/lib/editor";
import { basename, duration, platformName, size } from "@/lib/format";
import {
  type Filter,
  type LibraryItem,
  type Sort,
  loadLibrary,
  matches,
  setSort,
  toggleFavorite,
  trashItems,
  useLibrary,
  wantThumb,
} from "@/lib/library";
import { CLIP_HOTKEY_LABEL, HOTKEY_LABEL, startRecording, stopRecording, useRec } from "@/lib/recorder";
import { REPLAY_LENGTHS, lengthLabel, saveReplay, setReplay, useReplay } from "@/lib/replay";
import { addPaths, fail, useStore } from "@/lib/store";
import { cn } from "@/lib/utils";

const FILTERS: { id: Filter; label: string; icon: React.ReactNode }[] = [
  { id: "all", label: "All", icon: <LayoutGrid /> },
  { id: "recordings", label: "Recordings", icon: <CircleDot /> },
  { id: "clips", label: "Clips", icon: <Scissors /> },
  { id: "exports", label: "Exports", icon: <Upload /> },
  { id: "favorites", label: "Favorites", icon: <Star /> },
];

const SORTS: { id: Sort; label: string }[] = [
  { id: "newest", label: "Newest first" },
  { id: "oldest", label: "Oldest first" },
  { id: "longest", label: "Longest first" },
  { id: "largest", label: "Largest first" },
];

const stem = (name: string) => name.replace(/\.[^.]+$/, "");

/** The card's title: the recording's name (exports carry it before their platform). */
function title(item: LibraryItem): string {
  if (item.kind === "recording" || item.kind === "replay") return stem(item.name);
  return item.source ? stem(basename(item.source)) : stem(item.name).replace(/\.(tiktok|youtube|discord)(\.(clip|part)\d+)?$/, "");
}

/** "Recording", "TikTok", "TikTok clip 3", "Discord part 2". */
function kindLabel(item: LibraryItem): string {
  if (item.kind === "recording") return "Recording";
  if (item.kind === "replay") return "Instant clip";
  const p = item.platform ? platformName(item.platform) : "Export";
  if (item.kind === "clip") return `${p} clip ${item.number ?? ""}`.trim();
  if (item.kind === "part") return `${p} part ${item.number ?? ""}`.trim();
  return p;
}

/** "Today 10:24", "Yesterday 18:02", "Saturday", "Dec 1". */
function when(ms: number): string {
  const d = new Date(ms);
  const now = new Date();
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const days = Math.round((day(now) - day(d)) / 86400000);
  const time = d.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
  if (days === 0) return `Today ${time}`;
  if (days === 1) return `Yesterday ${time}`;
  if (days < 7) return d.toLocaleDateString(undefined, { weekday: "long" });
  return d.toLocaleDateString(undefined, { month: "short", day: "numeric", year: d.getFullYear() === now.getFullYear() ? undefined : "numeric" });
}

function resolution(item: LibraryItem): string | null {
  if (!item.width || !item.height) return null;
  const short = Math.min(item.width, item.height);
  const label = short >= 2160 ? "4K" : short >= 1440 ? "1440p" : short >= 1080 ? "1080p" : short >= 720 ? "720p" : `${short}p`;
  return item.height > item.width ? `${label} vertical` : label;
}

/** Recordings and instant clips open in the editor and export with the settings. */
const editable = (item: LibraryItem) => item.kind === "recording" || item.kind === "replay";

/** Open a recording in the editor; play anything else in the default player. */
function openItem(item: LibraryItem) {
  if (editable(item)) void openInEditor(item.path);
  else backend.openPath(item.path).catch(fail);
}

export function LibraryPage() {
  const listing = useLibrary((s) => s.listing);
  const loading = useLibrary((s) => s.loading);
  const error = useLibrary((s) => s.error);
  const filter = useLibrary((s) => s.filter);
  const query = useLibrary((s) => s.query);
  const sort = useLibrary((s) => s.sort);
  const favorites = useLibrary((s) => s.favorites);
  const folderPref = useRec((s) => s.prefs.folder);
  const [deleting, setDeleting] = useState<LibraryItem | null>(null);

  useEffect(() => {
    void loadLibrary();
  }, [folderPref]);

  // Read the folder again when the window comes back (files may have changed in Explorer).
  useEffect(() => {
    const back = () => document.visibilityState === "visible" && void loadLibrary();
    window.addEventListener("focus", back);
    return () => window.removeEventListener("focus", back);
  }, []);

  const items = listing?.items ?? [];
  const shown = useMemo(() => {
    const q = query.trim().toLowerCase();
    const list = items.filter((i) => matches(i, filter, favorites) && (!q || i.name.toLowerCase().includes(q) || kindLabel(i).toLowerCase().includes(q)));
    const by: Record<Sort, (a: LibraryItem, b: LibraryItem) => number> = {
      newest: (a, b) => b.modified - a.modified,
      oldest: (a, b) => a.modified - b.modified,
      longest: (a, b) => (b.duration ?? 0) - (a.duration ?? 0),
      largest: (a, b) => b.bytes - a.bytes,
    };
    return list.sort(by[sort]);
  }, [items, filter, query, sort, favorites]);

  return (
    <div className="flex min-w-0 flex-1 flex-col">
      <TopBar />
      <div className="flex min-h-0 flex-1">
        <Side />
        <section className="flex min-w-0 flex-1 flex-col">
          <div className="flex h-14 shrink-0 items-center gap-2 border-b px-5">
            <h1 className="text-base font-semibold">{FILTERS.find((f) => f.id === filter)?.label}</h1>
            <span className="text-sm text-muted-foreground tabular-nums">
              {shown.length} {shown.length === 1 ? "item" : "items"}
            </span>
            {loading && <Loader2 className="size-4 animate-spin text-muted-foreground" />}
            <div className="ml-auto flex items-center gap-2">
              <Select value={sort} onValueChange={(v) => setSort(v as Sort)}>
                <SelectTrigger size="sm" className="w-40" aria-label="Sort">
                  <ArrowDownWideNarrow className="opacity-60" />
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {SORTS.map((s) => (
                    <SelectItem key={s.id} value={s.id}>
                      {s.label}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
              <div className="relative">
                <Search className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground" />
                <Input
                  value={query}
                  onChange={(e) => useLibrary.setState({ query: e.target.value })}
                  placeholder="Search"
                  className="h-8 w-56 pl-8"
                  aria-label="Search the library"
                />
              </div>
              <Tooltip>
                <TooltipTrigger asChild>
                  <Button variant="ghost" size="icon-sm" onClick={() => void loadLibrary()} disabled={loading} aria-label="Refresh">
                    <RefreshCw className={cn(loading && "animate-spin")} />
                  </Button>
                </TooltipTrigger>
                <TooltipContent>Look in the folder again</TooltipContent>
              </Tooltip>
            </div>
          </div>

          <div className="min-h-0 flex-1 overflow-y-auto p-5">
            {error ? (
              <Empty icon={<FolderVideo />} title="Could not read the recordings folder" hint={error} />
            ) : !listing ? (
              <div className="grid h-full place-items-center text-muted-foreground">
                <Loader2 className="size-6 animate-spin" />
              </div>
            ) : !items.length ? (
              <Empty icon={<Film />} title="No recordings yet" hint={`Press ${HOTKEY_LABEL} anywhere, or the Record button above. Recordings, exports and clips show up here.`} record />
            ) : !shown.length ? (
              <Empty
                icon={filter === "favorites" ? <Star /> : <Search />}
                title={filter === "favorites" && !query ? "No favorites yet" : "Nothing matches"}
                hint={filter === "favorites" && !query ? "Star a video to keep it here." : "Try another search or filter."}
              />
            ) : (
              <div className="grid grid-cols-[repeat(auto-fill,minmax(260px,1fr))] gap-4">
                {shown.map((i) => (
                  <Card key={i.path} item={i} favorite={favorites.includes(i.path)} onDelete={() => setDeleting(i)} />
                ))}
              </div>
            )}
          </div>
        </section>
      </div>

      <AlertDialog open={!!deleting} onOpenChange={(o) => !o && setDeleting(null)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete this video?</AlertDialogTitle>
            <AlertDialogDescription>
              {deleting && basename(deleting.path)} goes to the Recycle Bin
              {deleting && editable(deleting) ? ", with its cursor log and edits. Its exports stay." : "."} You can restore it from there.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Keep it</AlertDialogCancel>
            <AlertDialogAction variant="destructive" onClick={() => deleting && void trashItems([deleting.path])}>
              Delete
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}

// ---- the strip at the top: hotkeys and Record ------------------------------------------------

function Keys({ keys }: { keys: string }) {
  return (
    <span className="flex items-center gap-1">
      {keys.split("+").map((k) => (
        <kbd key={k} className="rounded-md border border-b-2 bg-muted px-1.5 py-0.5 font-mono text-[11px] font-semibold text-foreground/80">
          {k.trim()}
        </kbd>
      ))}
    </span>
  );
}

function TopBar() {
  const phase = useRec((s) => s.phase);
  const elapsed = useRec((s) => s.elapsed);
  const marks = useRec((s) => s.marks);
  const setPage = useStore((s) => s.setPage);
  const replayOn = useRec((s) => s.prefs.replay);
  const seconds = useRec((s) => s.prefs.replaySeconds);
  const setPrefs = useRec((s) => s.setPrefs);
  const replay = useReplay((s) => s.phase);
  const replayError = useReplay((s) => s.error);
  const busy = phase !== "idle";

  const replayTone = replay === "on" || replay === "saving" ? "bg-emerald-500" : replay === "error" ? "bg-destructive" : replay === "paused" || replay === "starting" ? "bg-amber-400" : "bg-muted-foreground/40";
  const replayHint =
    replay === "on"
      ? `Keeping the last ${lengthLabel(seconds)}`
      : replay === "saving"
        ? "Saving the clip…"
        : replay === "paused"
          ? "Paused while recording"
          : replay === "starting"
            ? "Starting…"
            : replay === "error"
              ? (replayError ?? "Stopped")
              : "Off";

  return (
    <div className="flex h-14 shrink-0 items-center gap-5 border-b bg-sidebar/40 px-5">
      <div className="flex items-center gap-2 text-sm text-muted-foreground">
        <Keys keys={HOTKEY_LABEL} />
        <span>{busy ? "Stop" : "Record"}</span>
      </div>
      <div className="flex items-center gap-2 text-sm text-muted-foreground">
        <Keys keys={CLIP_HOTKEY_LABEL} />
        <span>{busy ? `Mark a clip${marks ? ` (${marks})` : ""}` : replayOn ? `Clip last ${lengthLabel(seconds)}` : "Clip (turn on Instant replay)"}</span>
      </div>

      <div className="flex items-center gap-2.5 rounded-lg border bg-background/60 py-1 pr-1 pl-3">
        <Tooltip>
          <TooltipTrigger asChild>
            <span className="flex items-center gap-2 text-sm">
              <span className={cn("size-2 rounded-full", replayTone, replay === "on" && "animate-pulse")} />
              <span className="font-medium">Instant replay</span>
            </span>
          </TooltipTrigger>
          <TooltipContent className="max-w-xs">
            {replayHint}. Keeps recording the screen in the background, so {CLIP_HOTKEY_LABEL} can save what just happened. Uses the
            GPU encoder all the time it is on, and pauses during full recordings.
          </TooltipContent>
        </Tooltip>
        <Switch checked={replayOn} onCheckedChange={setReplay} aria-label="Instant replay" />
        <Select value={String(seconds)} onValueChange={(v) => setPrefs({ replaySeconds: Number(v) })}>
          <SelectTrigger size="sm" className="h-7 w-[84px]" aria-label="Clip length">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {REPLAY_LENGTHS.map((s) => (
              <SelectItem key={s} value={String(s)}>
                {lengthLabel(s)}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        {replayOn && (
          <Button size="sm" variant="secondary" className="h-7" onClick={saveReplay} disabled={replay !== "on"}>
            {replay === "saving" ? <Loader2 className="animate-spin" /> : <Scissors />} Save clip
          </Button>
        )}
      </div>

      <div className="ml-auto flex items-center gap-2">
        <Tooltip>
          <TooltipTrigger asChild>
            <Button variant="ghost" size="sm" onClick={() => setPage("record")}>
              <SlidersHorizontal /> Recording settings
            </Button>
          </TooltipTrigger>
          <TooltipContent>Screen, microphone, camera and more</TooltipContent>
        </Tooltip>
        {busy ? (
          <Button variant="destructive" size="sm" onClick={() => void stopRecording()} disabled={phase === "finishing"}>
            {phase === "finishing" ? <Loader2 className="animate-spin" /> : <Square />}
            {phase === "finishing" ? "Saving…" : phase === "countdown" ? "Cancel" : `Stop · ${duration(elapsed)}`}
          </Button>
        ) : (
          <Button size="sm" onClick={() => void startRecording()}>
            <CircleDot /> Record
          </Button>
        )}
      </div>
    </div>
  );
}

// ---- left column: filters, folder, storage ------------------------------------------------------

function Side() {
  const listing = useLibrary((s) => s.listing);
  const filter = useLibrary((s) => s.filter);
  const favorites = useLibrary((s) => s.favorites);
  const setPrefs = useRec((s) => s.setPrefs);
  const items = listing?.items ?? [];
  const used = items.reduce((n, i) => n + i.bytes, 0);
  const { free, total } = listing ?? { free: null, total: null };
  const driveUsed = free !== null && total ? total - free : null;

  return (
    <aside className="flex w-56 shrink-0 flex-col border-r">
      <div className="space-y-0.5 p-3">
        <div className="px-2.5 pt-1 pb-2 text-[11px] font-semibold tracking-wider text-muted-foreground uppercase">Library</div>
        {FILTERS.map((f) => {
          const n = items.filter((i) => matches(i, f.id, favorites)).length;
          const on = filter === f.id;
          return (
            <button
              key={f.id}
              type="button"
              onClick={() => useLibrary.setState({ filter: f.id })}
              aria-current={on ? "true" : undefined}
              className={cn(
                "flex h-9 w-full items-center gap-2.5 rounded-lg px-2.5 text-sm transition-colors outline-none focus-visible:ring-3 focus-visible:ring-ring/50 [&_svg]:size-4",
                on ? "bg-accent font-medium text-accent-foreground" : "text-foreground/70 hover:bg-accent/60 hover:text-foreground",
              )}
            >
              <span className={cn(on ? "text-primary" : "text-foreground/50")}>{f.icon}</span>
              <span className="flex-1 text-left">{f.label}</span>
              <span className="text-xs text-muted-foreground tabular-nums">{n || ""}</span>
            </button>
          );
        })}
      </div>

      <div className="space-y-1 border-t p-3">
        <div className="px-2.5 pt-1 pb-1 text-[11px] font-semibold tracking-wider text-muted-foreground uppercase">Folder</div>
        <button
          type="button"
          title={listing?.folder}
          onClick={() => listing && backend.openPath(listing.folder).catch(fail)}
          className="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-left text-sm text-foreground/70 hover:bg-accent/60 hover:text-foreground [&_svg]:size-4"
        >
          <FolderOpen className="shrink-0 text-foreground/50" />
          <span className="min-w-0 flex-1 truncate">{listing ? basename(listing.folder) : "…"}</span>
        </button>
        <Button
          variant="ghost"
          size="sm"
          className="w-full justify-start px-2.5 text-muted-foreground"
          onClick={async () => {
            const f = await backend.pickFolder("Save recordings in").catch(fail);
            if (f) setPrefs({ folder: f });
          }}
        >
          <Pencil /> Change folder
        </Button>
      </div>

      <div className="mt-auto space-y-2 border-t p-4">
        <div className="flex items-center gap-2 text-[11px] font-semibold tracking-wider text-muted-foreground uppercase">
          <HardDrive className="size-3.5" /> Storage
        </div>
        {driveUsed !== null && total ? (
          <>
            <div className="relative h-1.5 overflow-hidden rounded-full bg-muted">
              <div className="absolute inset-y-0 left-0 bg-foreground/25" style={{ width: `${(driveUsed / total) * 100}%` }} />
              <div className="absolute inset-y-0 left-0 bg-primary" style={{ width: `${Math.max(0.5, (used / total) * 100)}%` }} />
            </div>
            <div className="text-xs text-muted-foreground">
              <span className="font-medium text-foreground">{size(used)}</span> in the library · {size(free!)} free of {size(total)}
            </div>
          </>
        ) : (
          <div className="text-xs text-muted-foreground">{size(used)} in the library</div>
        )}
      </div>
    </aside>
  );
}

// ---- cards ------------------------------------------------------------------------------------

function Thumb({ item }: { item: LibraryItem }) {
  const url = useLibrary((s) => s.thumbs[item.path]);
  const ref = useRef<HTMLDivElement>(null);

  // Only make thumbnails for cards that are (nearly) on screen.
  useEffect(() => {
    const el = ref.current;
    if (!el || url !== undefined) return;
    const io = new IntersectionObserver(
      (es) => {
        if (es.some((e) => e.isIntersecting)) {
          wantThumb(item);
          io.disconnect();
        }
      },
      { rootMargin: "300px" },
    );
    io.observe(el);
    return () => io.disconnect();
  }, [item, url]);

  const vertical = !!item.width && !!item.height && item.height > item.width;
  return (
    <div ref={ref} className="relative aspect-video w-full overflow-hidden bg-neutral-900">
      {url ? (
        <>
          {vertical && <img src={url} alt="" draggable={false} className="absolute inset-0 size-full scale-125 object-cover opacity-40 blur-xl" />}
          <img src={url} alt="" draggable={false} className={cn("absolute inset-0 size-full transition-transform duration-300 group-hover:scale-[1.03]", vertical ? "object-contain" : "object-cover")} />
        </>
      ) : (
        <div className="absolute inset-0 grid place-items-center text-white/30">{url === null ? <Film className="size-7" /> : <Loader2 className="size-5 animate-spin" />}</div>
      )}
    </div>
  );
}

function Card({ item, favorite, onDelete }: { item: LibraryItem; favorite: boolean; onDelete: () => void }) {
  const isRec = editable(item);
  const res = resolution(item);
  return (
    <div className="group flex min-w-0 flex-col overflow-hidden rounded-xl border bg-card transition-colors hover:border-foreground/20">
      <button type="button" onClick={() => openItem(item)} className="relative block outline-none focus-visible:ring-3 focus-visible:ring-ring/50" aria-label={isRec ? `Edit ${item.name}` : `Play ${item.name}`}>
        <Thumb item={item} />
        <div className="absolute inset-0 grid place-items-center bg-black/0 opacity-0 transition group-hover:bg-black/30 group-hover:opacity-100">
          <span className="grid size-12 place-items-center rounded-full bg-black/60 text-white backdrop-blur-sm [&_svg]:size-6">{isRec ? <Clapperboard /> : <Play />}</span>
        </div>
        <span
          className={cn(
            "absolute top-2 left-2 rounded-md px-1.5 py-0.5 text-[11px] font-semibold text-white backdrop-blur-sm",
            item.kind === "clip" || item.kind === "replay" ? "bg-primary/90 text-primary-foreground" : "bg-black/60",
          )}
        >
          {kindLabel(item)}
        </span>
        {item.duration !== null && (
          <span className="absolute right-2 bottom-2 rounded-md bg-black/70 px-1.5 py-0.5 font-mono text-[11px] font-semibold text-white tabular-nums">{duration(item.duration)}</span>
        )}
      </button>
      <div className="flex min-w-0 flex-1 flex-col gap-1 px-3 pt-2.5 pb-1">
        <div className="flex min-w-0 items-center gap-1.5">
          <div className="min-w-0 flex-1 truncate text-sm font-semibold" title={item.name}>
            {title(item)}
          </div>
          <Tooltip>
            <TooltipTrigger asChild>
              <button
                type="button"
                onClick={() => toggleFavorite(item.path)}
                aria-label={favorite ? "Remove from favorites" : "Add to favorites"}
                aria-pressed={favorite}
                className={cn("grid size-6 shrink-0 place-items-center rounded-md transition hover:bg-accent [&_svg]:size-4", favorite ? "text-amber-400" : "text-muted-foreground opacity-0 group-hover:opacity-100 focus-visible:opacity-100")}
              >
                <Star className={cn(favorite && "fill-current")} />
              </button>
            </TooltipTrigger>
            <TooltipContent>{favorite ? "Remove from favorites" : "Favorite"}</TooltipContent>
          </Tooltip>
        </div>
        <div className="flex min-w-0 flex-wrap items-center gap-x-1.5 text-xs text-muted-foreground">
          <span>{when(item.modified)}</span>
          <span>·</span>
          <span className="tabular-nums">{size(item.bytes)}</span>
          {res && (
            <>
              <span>·</span>
              <span>{res}</span>
            </>
          )}
          {isRec && item.cursor && (
            <Tooltip>
              <TooltipTrigger asChild>
                <MousePointerClick className="ml-0.5 size-3.5 text-primary/80" />
              </TooltipTrigger>
              <TooltipContent>Clicks logged: auto-zoom ready</TooltipContent>
            </Tooltip>
          )}
          {isRec && item.edited && (
            <Tooltip>
              <TooltipTrigger asChild>
                <Pencil className="ml-0.5 size-3.5 text-primary/80" />
              </TooltipTrigger>
              <TooltipContent>Edited</TooltipContent>
            </Tooltip>
          )}
        </div>
      </div>

      <div className="flex items-center gap-1 border-t px-1.5 py-1.5">
        {isRec ? (
          <>
            <Button variant="ghost" size="sm" className="flex-1 justify-start" onClick={() => void openInEditor(item.path)}>
              <Clapperboard /> Edit
            </Button>
            <Tooltip>
              <TooltipTrigger asChild>
                <Button variant="ghost" size="icon-sm" onClick={() => void addPaths([item.path])} aria-label="Export">
                  <Upload />
                </Button>
              </TooltipTrigger>
              <TooltipContent>Export with your settings</TooltipContent>
            </Tooltip>
          </>
        ) : (
          <Button variant="ghost" size="sm" className="flex-1 justify-start" onClick={() => backend.openPath(item.path).catch(fail)}>
            <PlayCircle /> Play
          </Button>
        )}
        <Tooltip>
          <TooltipTrigger asChild>
            <Button variant="ghost" size="icon-sm" onClick={() => backend.reveal(item.path).catch(fail)} aria-label="Show in folder">
              <FolderOpen />
            </Button>
          </TooltipTrigger>
          <TooltipContent>Show in folder</TooltipContent>
        </Tooltip>
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button variant="ghost" size="icon-sm" aria-label="More">
              <MoreHorizontal />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            {isRec ? (
              <DropdownMenuItem onSelect={() => backend.openPath(item.path).catch(fail)}>
                <Play /> Play
              </DropdownMenuItem>
            ) : (
              item.source && (
                <DropdownMenuItem onSelect={() => void openInEditor(item.source!)}>
                  <Clapperboard /> Edit the recording
                </DropdownMenuItem>
              )
            )}
            <DropdownMenuItem onSelect={() => toggleFavorite(item.path)}>
              <Star /> {favorite ? "Remove from favorites" : "Favorite"}
            </DropdownMenuItem>
            <DropdownMenuItem onSelect={() => backend.reveal(item.path).catch(fail)}>
              <FolderOpen /> Show in folder
            </DropdownMenuItem>
            <DropdownMenuSeparator />
            <DropdownMenuItem variant="destructive" onSelect={onDelete}>
              <Trash2 /> Delete
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
    </div>
  );
}

function Empty({ icon, title, hint, record }: { icon: React.ReactNode; title: string; hint: string; record?: boolean }) {
  return (
    <div className="grid h-full place-items-center">
      <div className="flex max-w-sm flex-col items-center gap-3 text-center">
        <div className="grid size-14 place-items-center rounded-2xl bg-muted text-muted-foreground [&_svg]:size-7">{icon}</div>
        <div className="text-base font-semibold">{title}</div>
        <p className="text-sm text-muted-foreground selectable">{hint}</p>
        {record && (
          <Button className="mt-1" onClick={() => void startRecording()}>
            <CircleDot /> Record
          </Button>
        )}
      </div>
    </div>
  );
}

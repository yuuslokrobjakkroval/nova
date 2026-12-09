import { Circle, Clapperboard, Cpu, Library, ListVideo, Loader2, Moon, Server, Sparkles, Sun } from "@/components/icons";

import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { Dot, type Tone } from "@/components/bits";
import { ExportsButton } from "@/components/exports-sheet";
import { installUpdate } from "@/lib/updater";
import { trackerLook } from "@/pages/tracker";
import { useRec } from "@/lib/recorder";
import { isDesktop } from "@/lib/platform";
import { useStore, type Page } from "@/lib/store";
import { useTheme } from "@/lib/theme";
import { cn } from "@/lib/utils";

interface NavDef {
  page: Page;
  icon: React.ReactNode;
  label: string;
}

const NAV: NavDef[] = isDesktop
  ? [
      { page: "library", icon: <Library />, label: "Library" },
      { page: "record", icon: <Circle />, label: "Record" },
      { page: "edit", icon: <Clapperboard />, label: "Edit" },
      { page: "system", icon: <Cpu />, label: "System" },
    ]
  : [
      { page: "queue", icon: <ListVideo />, label: "Queue" },
      { page: "system", icon: <Server />, label: "Server" },
    ];

/** The little indicator to the right of a nav item. */
function useNavExtra(page: Page): React.ReactNode {
  const active = useStore((s) => Object.values(s.jobs).filter((j) => j.state === "queued" || j.state === "running").length + s.uploads.length);
  const tracker = useStore((s) => s.tracker);
  const watching = useStore((s) => !!s.watch.folder);
  const caps = useStore((s) => s.caps);
  const update = useStore((s) => s.update.phase === "available");
  const recording = useRec((s) => s.phase === "recording" || s.phase === "starting" || s.phase === "finishing");
  if (page === "record" && recording) return <Dot tone="rec" pulse />;
  if (page === "queue" && active > 0)
    return <span className="grid h-5 min-w-5 place-items-center rounded-full bg-primary px-1.5 text-[11px] font-semibold text-primary-foreground tabular-nums">{active}</span>;
  if (page === "tracker" && tracker.running) {
    const look = trackerLook(tracker.running, tracker.last);
    return <Dot tone={look.tone} pulse={look.tone === "rec"} />;
  }
  if (page === "watch" && watching) return <Dot tone="ok" pulse />;
  if (page === "system" && caps.ready && !caps.ffmpeg) return <Dot tone="bad" />;
  if (page === "system" && update) return <Dot tone="info" pulse />;
  return null;
}

function NavItem({ page, icon, label }: NavDef) {
  const current = useStore((s) => s.page);
  const setPage = useStore((s) => s.setPage);
  const extra = useNavExtra(page);
  const on = current === page;
  return (
    <button
      type="button"
      onClick={() => setPage(page)}
      aria-current={on ? "page" : undefined}
      className={cn(
        "flex h-9 w-full items-center gap-2.5 rounded-lg px-2.5 text-sm transition-colors outline-none focus-visible:ring-3 focus-visible:ring-ring/50 [&_svg]:size-4",
        on ? "bg-sidebar-accent font-medium text-sidebar-accent-foreground" : "text-sidebar-foreground/70 hover:bg-sidebar-accent/60 hover:text-sidebar-foreground",
      )}
    >
      <span className={cn(on ? "text-primary" : "text-sidebar-foreground/50")}>{icon}</span>
      <span className="flex-1 text-left">{label}</span>
      {extra}
    </button>
  );
}

function StatusLine({ tone, label, detail, pulse }: { tone: Tone; label: string; detail?: string; pulse?: boolean }) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <div className="flex items-center gap-2 px-2.5 py-1 text-xs text-sidebar-foreground/70">
          <Dot tone={tone} pulse={pulse} />
          <span className="truncate">{label}</span>
        </div>
      </TooltipTrigger>
      {detail && (
        <TooltipContent side="right" className="max-w-xs whitespace-pre-line">
          {detail}
        </TooltipContent>
      )}
    </Tooltip>
  );
}

function ThemeButton({ side = "right" }: { side?: "right" | "bottom" }) {
  const { resolvedTheme, setTheme } = useTheme();
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button variant="ghost" size="icon-sm" onClick={() => setTheme(resolvedTheme === "dark" ? "light" : "dark")} aria-label="Toggle theme">
          {resolvedTheme === "dark" ? <Sun /> : <Moon />}
        </Button>
      </TooltipTrigger>
      <TooltipContent side={side}>{resolvedTheme === "dark" ? "Light mode" : "Dark mode"}</TooltipContent>
    </Tooltip>
  );
}

function Brand() {
  return (
    <div className="flex items-center gap-2.5">
      <img src="/logo.png" alt="" className="size-8 rounded-lg" />
      <div className="leading-tight">
        <div className="text-sm font-semibold tracking-tight">NovaScreen</div>
        <div className="text-[11px] text-sidebar-foreground/50">Sharper tutorial videos</div>
      </div>
    </div>
  );
}

export function AppSidebar() {
  const caps = useStore((s) => s.caps);
  const checks = useStore((s) => s.checks);
  const live = useStore((s) => s.live);
  const update = useStore((s) => s.update);
  const serverVersion = useStore((s) => s.serverVersion);

  const detail = (n: string) => checks.find((c) => c.name === n)?.detail ?? "";
  const version = isDesktop ? update.current : serverVersion;

  return (
    <nav className="hidden w-[220px] shrink-0 flex-col border-r bg-sidebar text-sidebar-foreground md:flex">
      <div className="flex h-16 items-center border-b border-sidebar-border px-4">
        <Brand />
      </div>

      <div className="flex-1 space-y-1 p-3">
        {NAV.map((n) => (
          <NavItem key={n.page} {...n} />
        ))}
      </div>

      {isDesktop && (
        <div className="px-3 pb-2">
          <ExportsButton className="w-full justify-start px-2.5 text-sidebar-foreground/70" />
        </div>
      )}

      {isDesktop && (update.phase === "available" || update.phase === "downloading" || update.phase === "installing") && (
        <div className="px-3 pb-3">
          <button
            type="button"
            disabled={update.phase !== "available"}
            onClick={() => void installUpdate()}
            className="flex w-full items-center gap-2.5 rounded-lg border border-primary/30 bg-primary/10 p-2.5 text-left transition-colors hover:bg-primary/15 disabled:cursor-default"
          >
            {update.phase === "available" ? <Sparkles className="size-4 shrink-0 text-primary" /> : <Loader2 className="size-4 shrink-0 animate-spin text-primary" />}
            <span className="min-w-0 flex-1">
              <span className="block text-xs font-medium">
                {update.phase === "available" ? `Update to ${update.version}` : update.phase === "downloading" ? "Downloading update…" : "Installing, restarting…"}
              </span>
              <span className="block text-[11px] text-sidebar-foreground/60">
                {update.phase === "available"
                  ? "Click to install and restart"
                  : update.total
                    ? `${Math.round((update.downloaded / update.total) * 100)}%`
                    : "NovaScreen restarts by itself"}
              </span>
            </span>
          </button>
        </div>
      )}

      <div className="space-y-0.5 border-t border-sidebar-border p-3">
        {!caps.ready ? (
          <StatusLine tone="off" label={isDesktop ? "Checking this PC…" : "Checking the server…"} />
        ) : (
          <>
            <StatusLine
              tone={!caps.ffmpeg ? "bad" : caps.gpu ? "ok" : "warn"}
              label={!caps.ffmpeg ? "FFmpeg missing" : caps.gpu ? "GPU encoder" : "CPU encoder"}
              detail={!caps.ffmpeg ? detail("ffmpeg") : detail("encoder")}
            />
            <StatusLine tone={caps.whisper ? "ok" : "warn"} label={caps.whisper ? "Captions ready" : "Captions unavailable"} detail={`${detail("whisper")}\n${detail("model")}`} />
          </>
        )}
        {!isDesktop && <StatusLine tone={live ? "ok" : "warn"} label={live ? "Live" : "Reconnecting…"} pulse={!live} />}
        <div className="flex items-center justify-between pt-2 pl-2.5">
          <span className="text-[11px] text-sidebar-foreground/40">{version ? `v${version}` : ""}</span>
          <ThemeButton />
        </div>
      </div>
    </nav>
  );
}

/** Phones (browser mode): brand, page switch and theme in a top bar instead of the sidebar. */
export function MobileHeader() {
  const page = useStore((s) => s.page);
  const setPage = useStore((s) => s.setPage);
  const live = useStore((s) => s.live);
  return (
    <header className="flex h-14 shrink-0 items-center gap-2 border-b bg-sidebar px-3 md:hidden">
      <Brand />
      <div className="ml-auto flex items-center gap-1">
        {!isDesktop && <Dot tone={live ? "ok" : "warn"} pulse={!live} className="mr-1" />}
        {NAV.map((n) => (
          <Button
            key={n.page}
            variant={page === n.page ? "secondary" : "ghost"}
            size="icon-sm"
            onClick={() => setPage(n.page)}
            aria-label={n.label}
            className={page === n.page ? "text-primary" : ""}
          >
            {n.icon}
          </Button>
        ))}
        <ThemeButton side="bottom" />
      </div>
    </header>
  );
}

import { Eye, FolderOpen, FolderSync, Play, Square } from "@/components/icons";

import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { ScrollArea } from "@/components/ui/scroll-area";
import { PageHeader, Pill, PlatformBadge } from "@/components/bits";
import { backend } from "@/lib/backend";
import { basename } from "@/lib/format";
import { fail, startWatch, stopWatch, useStore } from "@/lib/store";
import { cn } from "@/lib/utils";

export function WatchPage() {
  const folder = useStore((s) => s.watch.folder);
  const ui = useStore((s) => s.ui);
  const setUi = useStore((s) => s.setUi);
  const presets = useStore((s) => s.settings.presets);
  const setPage = useStore((s) => s.setPage);
  const watching = !!folder;
  const shown = folder || ui.watchFolder;

  return (
    <div className="flex min-w-0 flex-1 flex-col">
      <PageHeader title="Watch folder" description="New OBS recordings are queued automatically as soon as OBS finishes writing them" />
      <ScrollArea className="min-h-0 flex-1">
        <div className="mx-auto max-w-3xl space-y-5 p-6">
          <div className={cn("rounded-2xl border p-6", watching ? "border-success/25 bg-success/5" : "bg-card")}>
            <div className="flex items-start gap-5">
              <div className={cn("grid size-14 shrink-0 place-items-center rounded-2xl", watching ? "bg-success/15 text-success" : "bg-muted text-muted-foreground")}>
                <FolderSync className="size-7" />
              </div>
              <div className="min-w-0 flex-1 space-y-2">
                <Pill tone={watching ? "ok" : "off"} pulse={watching}>
                  {watching ? `Watching ${basename(folder!)}` : "Not watching"}
                </Pill>
                <p className="text-sm leading-relaxed">
                  {watching
                    ? "New recordings are added to the queue when OBS finishes them. Recordings already in the folder are left alone."
                    : "Point this at your OBS recording folder: each new recording is added to the queue when OBS finishes writing it."}
                </p>
              </div>
              {watching ? (
                <Button variant="destructive" size="lg" onClick={stopWatch}>
                  <Square /> Stop
                </Button>
              ) : (
                <Button size="lg" onClick={startWatch} disabled={!ui.watchFolder}>
                  <Play /> Start watching
                </Button>
              )}
            </div>
          </div>

          <Card>
            <CardHeader>
              <CardTitle>Folder</CardTitle>
              <CardDescription>In OBS: Settings → Output → Recording Path.</CardDescription>
            </CardHeader>
            <CardContent className="flex items-center gap-2">
              <div className="flex h-9 min-w-0 flex-1 items-center rounded-md border bg-background/50 px-3 text-sm" title={shown ?? ""}>
                <span className={cn("truncate selectable", !shown && "text-muted-foreground")}>{shown || "No folder chosen"}</span>
              </div>
              <Button
                variant="outline"
                disabled={watching}
                onClick={async () => {
                  try {
                    const d = await backend.pickFolder("Watch this folder for new recordings");
                    if (d) setUi({ watchFolder: d });
                  } catch (e) {
                    fail(e);
                  }
                }}
              >
                <FolderOpen /> Choose…
              </Button>
              {shown && (
                <Button variant="ghost" size="icon" aria-label="Open folder" onClick={() => backend.openPath(shown).catch(fail)}>
                  <Eye />
                </Button>
              )}
            </CardContent>
          </Card>

          <Card>
            <CardHeader>
              <CardTitle>What happens to new recordings</CardTitle>
              <CardDescription>They use the export settings from the Queue page, including changes you make while watching.</CardDescription>
            </CardHeader>
            <CardContent className="flex flex-wrap items-center gap-2">
              {presets.length ? presets.map((p) => <PlatformBadge key={p} p={p} />) : <span className="text-sm text-destructive">No platform chosen</span>}
              <Button variant="link" size="sm" className="ml-auto" onClick={() => setPage("queue")}>
                Change export settings
              </Button>
            </CardContent>
          </Card>
        </div>
      </ScrollArea>
    </div>
  );
}

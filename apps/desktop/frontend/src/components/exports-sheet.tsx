// Desktop: exports run in the background; this drawer shows them (the queue, without a page).

import { Loader2, Trash2, Upload } from "@/components/icons";
import { useShallow } from "zustand/react/shallow";

import { Button } from "@/components/ui/button";
import { ScrollArea } from "@/components/ui/scroll-area";
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from "@/components/ui/sheet";
import { JobCard } from "@/components/job-card";
import { clearFinished, useStore } from "@/lib/store";
import { cn } from "@/lib/utils";

export function useExportCounts() {
  return useStore(
    useShallow((s) => {
      const list = Object.values(s.jobs);
      const active = list.filter((j) => j.state === "queued" || j.state === "running").length;
      return { active, total: list.length };
    }),
  );
}

export function openExports() {
  useStore.setState({ exportsOpen: true });
}

/** A button that opens the drawer, with a spinner and count while something exports. */
export function ExportsButton({ className }: { className?: string }) {
  const { active, total } = useExportCounts();
  return (
    <Button variant="ghost" size="sm" className={cn("gap-1.5", className)} onClick={openExports}>
      {active > 0 ? <Loader2 className="animate-spin text-primary" /> : <Upload />}
      Exports
      {(active > 0 || total > 0) && (
        <span className={cn("grid h-5 min-w-5 place-items-center rounded-full px-1.5 text-[11px] font-semibold tabular-nums", active ? "bg-primary text-primary-foreground" : "bg-muted text-muted-foreground")}>
          {active || total}
        </span>
      )}
    </Button>
  );
}

export function ExportsSheet() {
  const open = useStore((s) => s.exportsOpen);
  const jobs = useStore((s) => s.jobs);
  const list = Object.values(jobs).sort((a, b) => b.id - a.id);
  const active = list.filter((j) => j.state === "queued" || j.state === "running").length;
  const finished = list.length - active;

  return (
    <Sheet open={open} onOpenChange={(v) => useStore.setState({ exportsOpen: v })}>
      <SheetContent side="right" className="w-full gap-0 p-0 sm:max-w-[560px]">
        <SheetHeader className="border-b">
          <SheetTitle>Exports</SheetTitle>
          <SheetDescription>
            {list.length ? (active ? `${active} exporting · ${finished} finished` : `All ${list.length} finished`) : "Export a recording from Edit and it shows up here."}
          </SheetDescription>
        </SheetHeader>
        <ScrollArea className="min-h-0 flex-1">
          <div className="space-y-3 p-4">
            {list.map((j) => (
              <JobCard key={j.id} j={j} />
            ))}
          </div>
        </ScrollArea>
        {finished > 0 && (
          <div className="border-t p-3">
            <Button variant="ghost" size="sm" onClick={() => void clearFinished()}>
              <Trash2 /> Clear finished
            </Button>
          </div>
        )}
      </SheetContent>
    </Sheet>
  );
}

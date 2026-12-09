import { useState } from "react";
import { ArrowDownToLine, CheckCircle2, Loader2, RefreshCw, Sparkles, TriangleAlert } from "@/components/icons";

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
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Progress } from "@/components/ui/progress";
import { Switch } from "@/components/ui/switch";
import { SettingRow } from "@/components/bits";
import { size } from "@/lib/format";
import { useStore } from "@/lib/store";
import { checkForUpdate, installUpdate } from "@/lib/updater";

function ago(t: number | null): string {
  if (!t) return "";
  const m = Math.round((Date.now() - t) / 60000);
  return m < 1 ? "just now" : m < 60 ? `${m} min ago` : `${Math.round(m / 60)} h ago`;
}

export function UpdatesCard() {
  const u = useStore((s) => s.update);
  const auto = useStore((s) => s.ui.autoUpdate);
  const setUi = useStore((s) => s.setUi);
  const active = useStore((s) => Object.values(s.jobs).filter((j) => j.state === "queued" || j.state === "running").length);
  const [confirm, setConfirm] = useState(false);
  const busy = u.phase === "checking" || u.phase === "downloading" || u.phase === "installing";
  const pct = u.total ? Math.min(100, Math.round((u.downloaded / u.total) * 100)) : 0;

  const install = () => (active ? setConfirm(true) : void installUpdate());

  return (
    <Card>
      <CardHeader>
        <CardTitle>Updates</CardTitle>
        <CardDescription>
          You have NovaScreen <span className="font-mono text-foreground">{u.current || "…"}</span>
        </CardDescription>
        <CardAction>
          <Button variant="outline" size="sm" disabled={busy} onClick={() => void checkForUpdate()}>
            <RefreshCw className={u.phase === "checking" ? "animate-spin" : ""} /> Check now
          </Button>
        </CardAction>
      </CardHeader>
      <CardContent className="space-y-4">
        {u.phase === "available" || u.phase === "downloading" || u.phase === "installing" ? (
          <div className="space-y-3 rounded-lg border border-primary/30 bg-primary/5 p-4">
            <div className="flex items-start gap-3">
              <div className="grid size-9 shrink-0 place-items-center rounded-lg bg-primary/15 text-primary">
                <Sparkles className="size-4" />
              </div>
              <div className="min-w-0 flex-1">
                <div className="text-sm font-medium">NovaScreen {u.version} is available</div>
                <div className="text-xs text-muted-foreground">
                  {u.date ? `Released ${new Date(u.date).toLocaleDateString()}. ` : ""}Installing takes under a minute; NovaScreen restarts by itself.
                </div>
              </div>
              {u.phase === "available" && (
                <Button onClick={install}>
                  <ArrowDownToLine /> Install
                </Button>
              )}
            </div>
            {u.notes && <pre className="max-h-48 overflow-auto rounded-md bg-background/60 p-3 font-sans text-xs leading-relaxed whitespace-pre-wrap selectable">{u.notes}</pre>}
            {u.phase === "downloading" && (
              <div className="space-y-1.5">
                <div className="flex justify-between text-xs text-muted-foreground">
                  <span>Downloading{u.total ? ` · ${size(u.downloaded)} of ${size(u.total)}` : "…"}</span>
                  <span className="font-mono tabular-nums">{u.total ? `${pct}%` : ""}</span>
                </div>
                <Progress value={pct} className="h-1.5" />
              </div>
            )}
            {u.phase === "installing" && (
              <div className="flex items-center gap-2 text-xs text-muted-foreground">
                <Loader2 className="size-3.5 animate-spin" /> Installing… NovaScreen closes and opens again.
              </div>
            )}
          </div>
        ) : u.phase === "error" ? (
          <div className="flex items-start gap-2 text-sm text-warning">
            <TriangleAlert className="mt-0.5 size-4 shrink-0" />
            <span>Could not check for updates: {u.error}.</span>
          </div>
        ) : u.phase === "latest" ? (
          <div className="flex items-center gap-2 text-sm">
            <CheckCircle2 className="size-4 text-success" /> You have the latest version
            <span className="text-xs text-muted-foreground">· checked {ago(u.checkedAt)}</span>
          </div>
        ) : u.phase === "checking" ? (
          <div className="flex items-center gap-2 text-sm text-muted-foreground">
            <Loader2 className="size-4 animate-spin" /> Checking…
          </div>
        ) : null}

        <SettingRow htmlFor="auto-update" title="Check for updates automatically" hint="When NovaScreen starts. Nothing is installed without you pressing Install.">
          <Switch id="auto-update" checked={auto} onCheckedChange={(v) => setUi({ autoUpdate: v })} />
        </SettingRow>
      </CardContent>

      <AlertDialog open={confirm} onOpenChange={setConfirm}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Install while exporting?</AlertDialogTitle>
            <AlertDialogDescription>
              {active} recording{active === 1 ? " is" : "s are"} still in the queue. Installing closes NovaScreen and stops the current export; it starts again after the update.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Later</AlertDialogCancel>
            <AlertDialogAction onClick={() => void installUpdate()}>Install now</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </Card>
  );
}

import { CircleDot, MousePointerClick, Play, Square, Wifi, ZoomIn } from "@/components/icons";

import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { ScrollArea } from "@/components/ui/scroll-area";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { PageHeader, Pill, SettingRow, type Tone } from "@/components/bits";
import { basename, duration } from "@/lib/format";
import { startTracker, stopTracker, useStore } from "@/lib/store";
import type { TrackerEvent } from "@/lib/types";
import { cn } from "@/lib/utils";

export interface TrackerLook {
  tone: Tone;
  label: string;
  text: string;
  live: boolean;
}

export function trackerLook(running: boolean, ev: TrackerEvent | null): TrackerLook {
  if (!running || !ev) return { tone: "off", label: "Tracker off", text: "Off. Start it before you record so NovaScreen knows where to zoom.", live: false };
  switch (ev.kind) {
    case "waiting":
      return { tone: "warn", label: "Waiting for OBS", text: `Waiting for OBS at ${ev.url}. Open OBS and turn on Tools → WebSocket Server Settings.`, live: false };
    case "connected":
      return { tone: "ok", label: "Tracker ready", text: `Connected to OBS ${ev.obs_version}. Press Record in OBS; the cursor is logged until you stop.`, live: true };
    case "recording_started":
      return {
        tone: "rec",
        label: "Logging cursor",
        text: ev.already ? "OBS was already recording: logging from now. Start a new recording for exact sync." : "Recording: logging cursor moves, clicks and typing.",
        live: true,
      };
    case "paused":
      return { tone: "warn", label: "Paused", text: "OBS recording paused.", live: false };
    case "resumed":
      return { tone: "rec", label: "Logging cursor", text: "Recording resumed.", live: true };
    case "status":
      return { tone: "rec", label: "Logging cursor", text: `Recording ${duration(ev.elapsed_s)} · ${ev.clicks} clicks so far.`, live: true };
    case "saved":
      return { tone: "ok", label: "Tracker ready", text: `Saved ${basename(ev.path)} (${ev.clicks} clicks, ${duration(ev.duration_s)}). Ready for the next recording.`, live: true };
    case "save_failed":
      return { tone: "bad", label: "Save failed", text: `Could not save ${ev.path}: ${ev.error}`, live: false };
    case "disconnected":
      return { tone: "warn", label: "OBS not connected", text: `${ev.reason} Retrying every few seconds…`, live: false };
    case "stopped":
      return { tone: "off", label: "Tracker off", text: "Off. Start it before you record so NovaScreen knows where to zoom.", live: false };
  }
}

const STEPS = [
  { icon: <Wifi className="size-4" />, title: "Connect to OBS", text: "In OBS: Tools → WebSocket Server Settings → Enable. Copy the password if authentication is on." },
  { icon: <CircleDot className="size-4" />, title: "Record as usual", text: "While OBS records, NovaScreen logs where the cursor is, when you click and when you type. Nothing is recorded but positions." },
  { icon: <ZoomIn className="size-4" />, title: "Auto-zoom", text: "A small .cursor.json lands next to the recording. TikTok exports then zoom in and follow your cursor." },
];

export function TrackerPage() {
  const tracker = useStore((s) => s.tracker);
  const ui = useStore((s) => s.ui);
  const setUi = useStore((s) => s.setUi);
  const monitors = useStore((s) => s.monitors);
  const look = trackerLook(tracker.running, tracker.last);

  return (
    <div className="flex min-w-0 flex-1 flex-col">
      <PageHeader title="Cursor tracker" description="Logs your cursor while OBS records, so TikTok exports can zoom in where the action is" />
      <ScrollArea className="min-h-0 flex-1">
        <div className="mx-auto max-w-3xl space-y-5 p-6">
          {/* status hero */}
          <div
            className={cn(
              "relative overflow-hidden rounded-2xl border p-6",
              look.tone === "rec" ? "border-tiktok/30 bg-tiktok/5" : look.tone === "ok" ? "border-success/25 bg-success/5" : "bg-card",
            )}
          >
            <div className="flex items-start gap-5">
              <div
                className={cn(
                  "grid size-14 shrink-0 place-items-center rounded-2xl",
                  look.tone === "rec" ? "bg-tiktok/15 text-tiktok" : look.tone === "ok" ? "bg-success/15 text-success" : look.tone === "warn" ? "bg-warning/15 text-warning" : "bg-muted text-muted-foreground",
                )}
              >
                <MousePointerClick className="size-7" />
              </div>
              <div className="min-w-0 flex-1 space-y-2">
                <Pill tone={look.tone} pulse={look.tone === "rec"}>
                  {look.label}
                </Pill>
                <p className="text-sm leading-relaxed selectable">{look.text}</p>
              </div>
              {tracker.running ? (
                <Button variant="destructive" size="lg" onClick={stopTracker}>
                  <Square /> Stop
                </Button>
              ) : (
                <Button size="lg" onClick={startTracker}>
                  <Play /> Start tracker
                </Button>
              )}
            </div>
          </div>

          <Card>
            <CardHeader>
              <CardTitle>Setup</CardTitle>
              <CardDescription>Change these while the tracker is off.</CardDescription>
            </CardHeader>
            <CardContent className="space-y-5">
              <div className="grid gap-4 sm:grid-cols-2">
                <div className="space-y-1.5">
                  <Label>Screen you record</Label>
                  <Select value={ui.monitor === null ? undefined : String(ui.monitor)} onValueChange={(v) => setUi({ monitor: Number(v) })} disabled={tracker.running}>
                    <SelectTrigger className="w-full">
                      <SelectValue placeholder="Choose a screen" />
                    </SelectTrigger>
                    <SelectContent>
                      {monitors.map((m) => (
                        <SelectItem key={m.index} value={String(m.index)}>
                          {m.index + 1}: {m.rect.width}×{m.rect.height}
                          {m.primary ? " (main)" : ""}
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                </div>
                <div className="space-y-1.5">
                  <Label htmlFor="tr-password">OBS WebSocket password</Label>
                  <Input
                    id="tr-password"
                    type="password"
                    autoComplete="off"
                    placeholder="Blank if authentication is off"
                    value={ui.password}
                    disabled={tracker.running}
                    onChange={(e) => setUi({ password: e.target.value })}
                  />
                </div>
                <div className="space-y-1.5 sm:col-span-2">
                  <Label htmlFor="tr-url">OBS address</Label>
                  <Input
                    id="tr-url"
                    value={ui.obsUrl}
                    disabled={tracker.running}
                    onChange={(e) => setUi({ obsUrl: e.target.value })}
                    onBlur={(e) => !e.target.value.trim() && setUi({ obsUrl: "ws://127.0.0.1:4455" })}
                    className="font-mono text-xs"
                  />
                </div>
              </div>
              <div className="space-y-4 rounded-lg border bg-muted/30 p-4">
                <SettingRow htmlFor="tr-remember" title="Remember the password" hint="Kept on this PC only. Off: you type it once per session.">
                  <Switch id="tr-remember" checked={ui.remember} onCheckedChange={(v) => setUi({ remember: v })} />
                </SettingRow>
                <SettingRow htmlFor="tr-auto" title="Start with NovaScreen" hint="Turn the tracker on whenever the app opens.">
                  <Switch id="tr-auto" checked={ui.trackerAuto} onCheckedChange={(v) => setUi({ trackerAuto: v })} />
                </SettingRow>
              </div>
            </CardContent>
          </Card>

          <div className="grid gap-3 sm:grid-cols-3">
            {STEPS.map((s, i) => (
              <div key={s.title} className="rounded-xl border bg-card/50 p-4">
                <div className="mb-3 flex items-center gap-2">
                  <span className="grid size-7 place-items-center rounded-lg bg-primary/10 text-primary">{s.icon}</span>
                  <span className="text-xs font-medium text-muted-foreground">Step {i + 1}</span>
                </div>
                <div className="text-sm font-medium">{s.title}</div>
                <p className="mt-1 text-xs leading-relaxed text-muted-foreground">{s.text}</p>
              </div>
            ))}
          </div>
        </div>
      </ScrollArea>
    </div>
  );
}

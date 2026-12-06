import { CheckCircle2, FolderOpen, LogOut, Monitor, Moon, RefreshCw, Server, Sun, XCircle } from "lucide-react";
import { useState } from "react";
import { useTheme } from "@/lib/theme";

import { Button } from "@/components/ui/button";
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { ScrollArea } from "@/components/ui/scroll-area";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { PageHeader } from "@/components/bits";
import { UpdatesCard } from "@/components/updates-card";
import { isDesktop } from "@/lib/platform";
import { disconnectEvents, web } from "@/lib/web";
import { backend } from "@/lib/backend";
import { fail, runDoctor, useStore } from "@/lib/store";

const CHECK_NAMES: Record<string, { title: string; missing: string }> = {
  ffmpeg: { title: "FFmpeg", missing: isDesktop ? "Required. Install it (winget install Gyan.FFmpeg) and restart Scaler." : "Required. Install it on the server PC and restart the server." },
  ffprobe: { title: "FFprobe", missing: "Comes with FFmpeg." },
  encoder: { title: "GPU encoder (NVENC)", missing: "Exports still work on the CPU, just slower. Update the NVIDIA driver." },
  whisper: { title: "whisper.cpp", missing: "Needed for captions, parts and chapters. Put whisper-cli in the data folder." },
  model: { title: "Speech model", missing: "Put a ggml model (e.g. ggml-medium.en.bin) in the data folder's models\\ subfolder." },
};

export function SystemPage() {
  const checks = useStore((s) => s.checks);
  const ready = useStore((s) => s.caps.ready);
  const dataDir = useStore((s) => s.dataDir);
  const serverVersion = useStore((s) => s.serverVersion);
  const live = useStore((s) => s.live);
  const { theme, setTheme } = useTheme();
  const [busy, setBusy] = useState(false);

  return (
    <div className="flex min-w-0 flex-1 flex-col">
      <PageHeader title={isDesktop ? "System" : "Server"} description={isDesktop ? "What Scaler found on this PC, updates and app preferences" : "What the Scaler server found on its PC, and this browser's preferences"} />
      <ScrollArea className="min-h-0 flex-1">
        <div className="mx-auto max-w-3xl space-y-5 p-6">
          <Card>
            <CardHeader>
              <CardTitle>Machine check</CardTitle>
              <CardDescription>{isDesktop ? "Tools Scaler uses to read, edit and encode video." : "Tools the server uses to read, edit and encode video."}</CardDescription>
              <CardAction>
                <Button
                  variant="outline"
                  size="sm"
                  disabled={busy}
                  onClick={async () => {
                    setBusy(true);
                    await runDoctor();
                    setBusy(false);
                  }}
                >
                  <RefreshCw className={busy ? "animate-spin" : ""} /> Check again
                </Button>
              </CardAction>
            </CardHeader>
            <CardContent>
              <div className="divide-y rounded-lg border">
                {!ready && <div className="p-4 text-sm text-muted-foreground">Checking…</div>}
                {checks.map((c) => {
                  const n = CHECK_NAMES[c.name] ?? { title: c.name, missing: "" };
                  return (
                    <div key={c.name} className="flex items-start gap-3 p-3.5">
                      {c.ok ? <CheckCircle2 className="mt-0.5 size-4 shrink-0 text-success" /> : <XCircle className="mt-0.5 size-4 shrink-0 text-destructive" />}
                      <div className="min-w-0 flex-1">
                        <div className="text-sm font-medium">{n.title}</div>
                        <div className="text-xs break-words text-muted-foreground selectable">{c.detail}</div>
                        {!c.ok && n.missing && <div className="mt-1 text-xs text-warning">{n.missing}</div>}
                      </div>
                    </div>
                  );
                })}
              </div>
            </CardContent>
          </Card>

          {isDesktop && <UpdatesCard />}

          {!isDesktop && (
            <Card>
              <CardHeader>
                <CardTitle>Connection</CardTitle>
                <CardDescription>This browser is logged in to the Scaler server{serverVersion ? ` (version ${serverVersion})` : ""}.</CardDescription>
              </CardHeader>
              <CardContent className="flex flex-wrap items-center gap-3">
                <div className="flex min-w-0 flex-1 items-center gap-2 text-sm">
                  <Server className="size-4 text-muted-foreground" />
                  <span className="truncate font-mono text-xs selectable">{location.host}</span>
                  <span className={live ? "text-xs text-success" : "text-xs text-warning"}>{live ? "· live" : "· reconnecting…"}</span>
                </div>
                <Button
                  variant="outline"
                  onClick={async () => {
                    await web.logout().catch(() => {});
                    disconnectEvents();
                    useStore.setState({ authed: false, jobs: {} });
                  }}
                >
                  <LogOut /> Log out
                </Button>
              </CardContent>
            </Card>
          )}

          {isDesktop && <Card>
            <CardHeader>
              <CardTitle>Data folder</CardTitle>
              <CardDescription>whisper.cpp, speech models and the job list live here.</CardDescription>
            </CardHeader>
            <CardContent className="flex items-center gap-2">
              <div className="flex h-9 min-w-0 flex-1 items-center rounded-md border bg-background/50 px-3 font-mono text-xs">
                <span className="truncate selectable">{dataDir || "…"}</span>
              </div>
              <Button variant="outline" disabled={!dataDir} onClick={() => backend.openPath(dataDir).catch(fail)}>
                <FolderOpen /> Open
              </Button>
            </CardContent>
          </Card>}

          <Card>
            <CardHeader>
              <CardTitle>Appearance</CardTitle>
              <CardDescription>Dark suits screen-recording sessions; light is there if you prefer it.</CardDescription>
            </CardHeader>
            <CardContent>
              <ToggleGroup type="single" variant="outline" spacing={0} value={theme} onValueChange={(v) => v && setTheme(v)}>
                {[
                  ["dark", "Dark", <Moon key="d" />],
                  ["light", "Light", <Sun key="l" />],
                  ["system", "Match Windows", <Monitor key="s" />],
                ].map(([v, l, icon]) => (
                  <ToggleGroupItem key={v as string} value={v as string} className="gap-1.5 px-3 data-[state=on]:bg-primary/12 data-[state=on]:text-primary">
                    {icon} {l}
                  </ToggleGroupItem>
                ))}
              </ToggleGroup>
            </CardContent>
          </Card>
        </div>
      </ScrollArea>
    </div>
  );
}

import { CheckCircle2, FolderOpen, KeyRound, LogOut, RefreshCw, Server, XCircle } from "@/components/icons";
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useTheme } from "@/lib/theme";

import { Button } from "@/components/ui/button";
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { ScrollArea } from "@/components/ui/scroll-area";
import { Switch } from "@/components/ui/switch";
import SegmentedControl from "@/components/arc/segmented-control/segmented-control";
import { PageHeader } from "@/components/bits";
import { UpdatesCard } from "@/components/updates-card";
import { isDesktop } from "@/lib/platform";
import { disconnectEvents, web } from "@/lib/web";
import { backend } from "@/lib/backend";
import { fail, runDoctor, useStore } from "@/lib/store";

const CHECK_NAMES: Record<string, { title: string; missing: string }> = {
  ffmpeg: { title: "FFmpeg", missing: isDesktop ? "Required. Install it (winget install Gyan.FFmpeg) and restart NovaScreen." : "Required. Install it on the server PC and restart the server." },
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
      <PageHeader title={isDesktop ? "System" : "Server"} description={isDesktop ? "What NovaScreen found on this PC, updates and app preferences" : "What the NovaScreen server found on its PC, and this browser's preferences"} />
      <ScrollArea className="min-h-0 flex-1">
        <div className="mx-auto max-w-3xl space-y-5 p-6">
          <Card>
            <CardHeader>
              <CardTitle>Machine check</CardTitle>
              <CardDescription>{isDesktop ? "Tools NovaScreen uses to read, edit and encode video." : "Tools the server uses to read, edit and encode video."}</CardDescription>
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
                <CardDescription>This browser is logged in to the NovaScreen server{serverVersion ? ` (version ${serverVersion})` : ""}.</CardDescription>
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

          {isDesktop && <ClaudeKey />}

          {isDesktop && <StartAsBar />}

          <Card>
            <CardHeader>
              <CardTitle>Appearance</CardTitle>
              <CardDescription>Dark suits screen-recording sessions; light is there if you prefer it.</CardDescription>
            </CardHeader>
            <CardContent>
              <SegmentedControl
                label="Theme"
                options={[
                  { value: "dark", label: "Dark" },
                  { value: "light", label: "Light" },
                  { value: "system", label: "Match Windows" },
                ]}
                value={theme}
                onValueChange={setTheme}
              />
            </CardContent>
          </Card>
        </div>
      </ScrollArea>
    </div>
  );
}

/** The Claude API key that lets auto clips pick the best moments (scaler-core clips.rs). */
function ClaudeKey() {
  const [status, setStatus] = useState<"env" | "saved" | "none" | null>(null);
  const [draft, setDraft] = useState("");
  const refresh = () => backend.clipKeyStatus().then(setStatus, () => setStatus(null));
  useEffect(() => {
    void refresh();
  }, []);
  const save = async (key: string | null) => {
    try {
      await backend.clipKeySet(key);
      setDraft("");
      await refresh();
    } catch (e) {
      fail(e);
    }
  };
  return (
    <Card>
      <CardHeader>
        <CardTitle>Auto clips</CardTitle>
        <CardDescription>
          Claude picks the best moments of a recording from its transcript. Only the words are sent, to Anthropic's API, billed to your API key (a few cents
          per recording).
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-2">
        {status === "env" ? (
          <div className="flex items-center gap-2 text-sm">
            <CheckCircle2 className="size-4 text-success" /> Using the key in the ANTHROPIC_API_KEY environment variable.
          </div>
        ) : status === "saved" ? (
          <div className="flex items-center gap-2">
            <div className="flex min-w-0 flex-1 items-center gap-2 text-sm">
              <CheckCircle2 className="size-4 text-success" /> A Claude API key is saved on this PC.
            </div>
            <Button variant="outline" onClick={() => void save(null)}>
              Remove
            </Button>
          </div>
        ) : (
          <form
            className="flex items-center gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              if (draft.trim()) void save(draft);
            }}
          >
            <div className="relative min-w-0 flex-1">
              <KeyRound className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground" />
              <Input
                type="password"
                autoComplete="off"
                spellCheck={false}
                className="pl-8 font-mono text-xs"
                placeholder="Claude API key (sk-ant-...)"
                value={draft}
                onChange={(e) => setDraft(e.target.value)}
              />
            </div>
            <Button type="submit" disabled={!draft.trim()}>
              Save
            </Button>
          </form>
        )}
        {status !== "env" && (
          <p className="text-xs text-muted-foreground">
            Create one at platform.claude.com under API keys. It is kept in the data folder as anthropic-key.txt. Without a key, only moments marked with the
            clip hotkey become clips.
          </p>
        )}
      </CardContent>
    </Card>
  );
}

/** Start as the small floating recording bar (bar.rs), or as this window. */
function StartAsBar() {
  const [on, setOn] = useState<boolean | null>(null);
  useEffect(() => {
    invoke<boolean>("bar_start_get").then(setOn, () => setOn(null));
  }, []);
  return (
    <Card>
      <CardHeader>
        <CardTitle>Start-up</CardTitle>
        <CardDescription>How NovaScreen opens.</CardDescription>
      </CardHeader>
      <CardContent className="flex items-center gap-4">
        <div className="min-w-0 flex-1">
          <div className="text-sm font-medium">Start as a small recording bar</div>
          <div className="text-xs text-muted-foreground">
            A bar at the bottom of the screen with what to record, your devices and REC. Its expand button, or finishing a recording, opens this window.
          </div>
        </div>
        <Switch
          checked={on ?? true}
          disabled={on === null}
          onCheckedChange={(v) => {
            setOn(v);
            invoke("bar_start_set", { on: v }).catch(fail);
          }}
        />
      </CardContent>
    </Card>
  );
}

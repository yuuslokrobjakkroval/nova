import { Check, ChevronDown, FolderOpen, RotateCcw, Scissors, Subtitles, ListOrdered, SplitSquareVertical, Info, Sparkles } from "@/components/icons";
import { useEffect, useState } from "react";

import { Button } from "@/components/ui/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { ScrollArea } from "@/components/ui/scroll-area";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Separator } from "@/components/ui/separator";
import { Slider } from "@/components/arc/slider/slider";
import { Switch } from "@/components/ui/switch";
import SegmentedControl from "@/components/arc/segmented-control/segmented-control";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { SettingRow } from "@/components/bits";
import { LookSection } from "@/components/look-section";
import { VoicePicker, ZoomLookPicker } from "@/components/pickers";
import { backend } from "@/lib/backend";
import { PLATFORMS } from "@/lib/format";
import { fail, useStore, type Reframe } from "@/lib/store";
import { cn } from "@/lib/utils";
import { isDesktop } from "@/lib/platform";
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from "@/components/ui/sheet";
import { toast } from "sonner";

function Section({ title, badge, children }: { title: string; badge?: string; children: React.ReactNode }) {
  return (
    <section className="space-y-3 px-5 py-4">
      <h3 className="flex items-center gap-2 text-xs font-semibold tracking-wide text-muted-foreground uppercase">
        {title}
        {badge && <span className="rounded-full bg-tiktok/12 px-1.5 py-px text-[10px] font-medium tracking-normal text-tiktok normal-case">{badge}</span>}
      </h3>
      {children}
    </section>
  );
}

function SubControl({ children }: { children: React.ReactNode }) {
  return <div className="ml-1 border-l-2 border-primary/30 pl-3">{children}</div>;
}

const REFRAME_HELP: Record<Reframe, string> = {
  "": isDesktop
    ? "Follows the cursor when the tracker logged this recording; otherwise shows the whole screen."
    : "Follows the cursor when you upload the tracker's .cursor.json with the recording; otherwise shows the whole screen.",
  auto: isDesktop
    ? "Zooms in while you click or type and follows the cursor. Needs a cursor log from the tracker."
    : "Zooms in while you click or type. Upload the .cursor.json from the tracker with the recording.",
  fit: "The whole screen, sharp, over a blurred copy of itself.",
  crop: "Fills the vertical frame with a full-height slice of the screen.",
};

function SliderField({
  label,
  value,
  display,
  min,
  max,
  step,
  onChange,
}: {
  label: string;
  value: number;
  display: string;
  min: number;
  max: number;
  step: number;
  onChange: (v: number) => void;
}) {
  return <Slider label={label} value={value} min={min} max={max} step={step} format={() => display} onValueChange={onChange} />;
}

/** The settings themselves; shown in the side panel or, on narrow screens, a drawer. */
export function SettingsBody() {
  const s = useStore((x) => x.settings);
  const set = useStore((x) => x.setSettings);
  const reset = useStore((x) => x.resetSettings);
  const whisper = useStore((x) => x.caps.whisper);

  const togglePreset = (p: (typeof PLATFORMS)[number]["id"]) =>
    set({ presets: s.presets.includes(p) ? s.presets.filter((x) => x !== p) : [...s.presets, p] });

  const zoomMode = s.reframe === "auto" ? "auto" : s.reframe === "fit" ? "fit" : null;
  const zoom = zoomMode === "auto" ? s.zoom_auto : s.zoom_fit;
  const showFocus = s.reframe === "crop" || (s.reframe === "fit" && s.zoom_fit > 1.01);
  const vertical = s.presets.includes("tiktok");

  return (
    <>
        <Section title="Platforms">
          <div className="grid grid-cols-3 gap-2">
            {PLATFORMS.map((p) => {
              const on = s.presets.includes(p.id);
              return (
                <button
                  key={p.id}
                  type="button"
                  onClick={() => togglePreset(p.id)}
                  aria-pressed={on}
                  className={cn(
                    "relative flex flex-col items-start gap-0.5 rounded-lg border p-2.5 text-left transition-all outline-none focus-visible:ring-3 focus-visible:ring-ring/50",
                    on ? "border-primary/60 bg-primary/8 shadow-xs" : "hover:bg-muted/60",
                  )}
                >
                  <span className={cn("text-sm font-medium", on && `text-${p.id}`)}>{p.name}</span>
                  <span className="text-[11px] leading-tight text-muted-foreground">{p.hint}</span>
                  {on && (
                    <span className="absolute top-1.5 right-1.5 grid size-4 place-items-center rounded-full bg-primary text-primary-foreground">
                      <Check className="size-3" strokeWidth={3} />
                    </span>
                  )}
                </button>
              );
            })}
          </div>
          {!s.presets.length && <p className="text-xs text-destructive">Choose at least one platform.</p>}

          {isDesktop && <div className="space-y-1.5">
            <Label className="text-xs text-muted-foreground">Save exports to</Label>
            <div className="flex items-center gap-2">
              <div className="flex h-8 min-w-0 flex-1 items-center rounded-md border bg-background/50 px-2.5 text-xs" title={s.out_dir ?? ""}>
                <span className={cn("truncate", !s.out_dir && "text-muted-foreground")}>{s.out_dir || "Next to each recording"}</span>
              </div>
              <Button
                variant="outline"
                size="sm"
                onClick={async () => {
                  try {
                    const d = await backend.pickFolder("Save exports to");
                    if (d) set({ out_dir: d });
                  } catch (e) {
                    fail(e);
                  }
                }}
              >
                <FolderOpen /> Change
              </Button>
              {s.out_dir && (
                <Tooltip>
                  <TooltipTrigger asChild>
                    <Button variant="ghost" size="icon-sm" onClick={() => set({ out_dir: null })} aria-label="Next to each recording">
                      <RotateCcw />
                    </Button>
                  </TooltipTrigger>
                  <TooltipContent>Back to: next to each recording</TooltipContent>
                </Tooltip>
              )}
            </div>
          </div>}
        </Section>

        <Separator />

        <Section title="Editing">
          <SettingRow
            htmlFor="opt-cut"
            title={
              <span className="flex items-center gap-1.5">
                <Scissors className="size-3.5 text-muted-foreground" /> Cut long pauses
              </span>
            }
            hint="Removes dead air while keeping natural breathing room."
          >
            <Switch id="opt-cut" checked={s.cut_silence} onCheckedChange={(v) => set({ cut_silence: v })} />
          </SettingRow>

          <SettingRow
            htmlFor="opt-captions"
            disabled={!whisper}
            title={
              <span className="flex items-center gap-1.5">
                <Subtitles className="size-3.5 text-muted-foreground" /> Captions
              </span>
            }
            hint={whisper ? "Burned in for TikTok and Discord, a subtitle file for YouTube." : "Unavailable: whisper.cpp or its model is missing (see System)."}
          >
            <Switch id="opt-captions" checked={s.captions && whisper} disabled={!whisper} onCheckedChange={(v) => set({ captions: v })} />
          </SettingRow>
          {s.captions && whisper && (
            <SubControl>
              <Label htmlFor="opt-prompt" className="mb-1.5 text-xs text-muted-foreground">
                Words to spell right
              </Label>
              <Input
                id="opt-prompt"
                className="h-8 text-xs"
                placeholder="e.g. Rust, Tauri, Kubernetes, Proxmox"
                value={s.caption_prompt}
                onChange={(e) => set({ caption_prompt: e.target.value })}
              />
            </SubControl>
          )}

          <SettingRow
            htmlFor="opt-split"
            title={
              <span className="flex items-center gap-1.5">
                <SplitSquareVertical className="size-3.5 text-muted-foreground" /> Split into parts
              </span>
            }
            hint="Short parts that end on a sentence, for TikTok and Discord."
          >
            <Switch id="opt-split" checked={s.split} onCheckedChange={(v) => set({ split: v })} />
          </SettingRow>
          {s.split && (
            <SubControl>
              <div className="flex items-center justify-between gap-3">
                <Label className="text-xs text-muted-foreground">Longest part</Label>
                <Select value={String(s.part_max)} onValueChange={(v) => set({ part_max: Number(v) })}>
                  <SelectTrigger size="sm" className="w-28 text-xs">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {[
                      [60, "1 min"],
                      [90, "1.5 min"],
                      [120, "2 min"],
                      [180, "3 min"],
                      [300, "5 min"],
                      [600, "10 min"],
                    ].map(([v, l]) => (
                      <SelectItem key={v} value={String(v)}>
                        {l}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </div>
            </SubControl>
          )}

          <SettingRow
            htmlFor="opt-chapters"
            title={
              <span className="flex items-center gap-1.5">
                <ListOrdered className="size-3.5 text-muted-foreground" /> Chapters
              </span>
            }
            hint="Titled chapters from what you say, embedded and ready to paste on YouTube."
          >
            <Switch id="opt-chapters" checked={s.chapters} onCheckedChange={(v) => set({ chapters: v })} />
          </SettingRow>
          {s.chapters && (
            <SubControl>
              <div className="flex items-center justify-between gap-3">
                <Label className="text-xs text-muted-foreground">Shortest chapter</Label>
                <Select value={String(s.chapter_min)} onValueChange={(v) => set({ chapter_min: Number(v) })}>
                  <SelectTrigger size="sm" className="w-28 text-xs">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {[
                      [20, "20 s"],
                      [30, "30 s"],
                      [60, "1 min"],
                      [120, "2 min"],
                    ].map(([v, l]) => (
                      <SelectItem key={v} value={String(v)}>
                        {l}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </div>
            </SubControl>
          )}
        </Section>

        <Separator />

        <ClipsSection whisper={whisper} />

        <Separator />

        <Section title="Look">
          <ZoomLookPicker />
          <LookSection />
        </Section>

        <Separator />

        <Section title="Voice">
          <VoicePicker />
        </Section>

        <Separator />

        <Section title="Vertical framing" badge="TikTok">
          <div className={cn("space-y-3", !vertical && "opacity-60")}>
            <SegmentedControl
              label="Vertical framing"
              fullWidth
              options={[
                { value: "automatic", label: "Automatic" },
                { value: "auto", label: "Follow" },
                { value: "fit", label: "Whole" },
                { value: "crop", label: "Crop" },
              ]}
              value={s.reframe || "automatic"}
              onValueChange={(v) => set({ reframe: (v === "automatic" ? "" : v) as Reframe })}
            />
            <p className="flex gap-1.5 text-xs text-muted-foreground">
              <Info className="mt-px size-3.5 shrink-0" />
              {REFRAME_HELP[s.reframe]}
            </p>

            {(s.reframe === "" || s.reframe === "auto") && (
              <div className="flex items-center justify-between gap-3">
                <Label className="text-sm">Window shape</Label>
                <SegmentedControl
                  label="Window shape"
                  options={[
                    { value: "1", label: "1:1" },
                    { value: "1.3333", label: "4:3" },
                    { value: "1.7778", label: "16:9" },
                  ]}
                  value={String(s.window_aspect)}
                  onValueChange={(v) => set({ window_aspect: Number(v) })}
                />
              </div>
            )}
            {zoomMode && (
              <SliderField
                label="Zoom"
                value={zoom}
                display={`${zoom.toFixed(1)}×`}
                min={zoomMode === "auto" ? 1.2 : 1}
                max={3}
                step={0.1}
                onChange={(v) => set(zoomMode === "auto" ? { zoom_auto: v } : { zoom_fit: v })}
              />
            )}
            {showFocus && (
              <SliderField
                label="Show which part"
                value={s.focus_x}
                display={s.focus_x < 0.34 ? "left" : s.focus_x > 0.66 ? "right" : "middle"}
                min={0}
                max={1}
                step={0.05}
                onChange={(v) => set({ focus_x: v })}
              />
            )}
          </div>
        </Section>

        <Separator />

        <Collapsible>
          <CollapsibleTrigger className="group/adv flex w-full items-center justify-between px-5 py-4 text-xs font-semibold tracking-wide text-muted-foreground uppercase hover:text-foreground">
            Advanced
            <ChevronDown className="size-4 transition-transform group-data-[state=open]/adv:rotate-180" />
          </CollapsibleTrigger>
          <CollapsibleContent>
            <div className="space-y-4 px-5 pb-5">
              <SliderField
                label="Sharpening"
                value={s.sharpen}
                display={s.sharpen === 0 ? "off" : s.sharpen <= 0.5 ? "subtle" : "strong"}
                min={0}
                max={1}
                step={0.1}
                onChange={(v) => set({ sharpen: v })}
              />
              <div className="space-y-1.5">
                <SliderField
                  label="System sound under your voice"
                  value={s.system_volume}
                  display={s.system_volume === 0 ? "off" : `${Math.round(s.system_volume * 100)}%`}
                  min={0}
                  max={1}
                  step={0.05}
                  onChange={(v) => set({ system_volume: v })}
                />
                <p className="text-xs text-muted-foreground">App sounds, music and videos playing while you record with NovaScreen. Older recordings and OBS files have them mixed in, so this does not apply there.</p>
              </div>

              <div className="flex items-center justify-between gap-3">
                <Label className="text-sm">Discord limit</Label>
                <Select value={String(s.discord_mb)} onValueChange={(v) => set({ discord_mb: Number(v) })}>
                  <SelectTrigger size="sm" className="w-40 text-xs">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="10">10 MB (free)</SelectItem>
                    <SelectItem value="50">50 MB (Nitro Basic)</SelectItem>
                    <SelectItem value="500">500 MB (Nitro)</SelectItem>
                  </SelectContent>
                </Select>
              </div>

              <div className="grid grid-cols-2 gap-3">
                <div className="space-y-1.5">
                  <Label htmlFor="opt-track" className="text-xs text-muted-foreground">
                    Audio track
                  </Label>
                  <Input
                    id="opt-track"
                    type="number"
                    min={0}
                    max={5}
                    step={1}
                    className="h-8 text-xs"
                    value={s.audio_track}
                    onChange={(e) => set({ audio_track: Math.max(0, Math.min(5, Number(e.target.value) || 0)) })}
                  />
                </div>
                <div className="space-y-1.5">
                  <Label htmlFor="opt-offset" className="text-xs text-muted-foreground">
                    Cursor sync (s)
                  </Label>
                  <Input
                    id="opt-offset"
                    type="number"
                    min={-3}
                    max={3}
                    step={0.1}
                    className="h-8 text-xs"
                    value={s.cursor_offset}
                    onChange={(e) => set({ cursor_offset: Math.max(-3, Math.min(3, Number(e.target.value) || 0)) })}
                  />
                </div>
              </div>

              {isDesktop && (
                <>
                  <SettingRow htmlFor="opt-cpu" title="CPU encoder" hint="Only if the GPU encoder misbehaves. Much slower.">
                    <Switch id="opt-cpu" checked={s.cpu} onCheckedChange={(v) => set({ cpu: v })} />
                  </SettingRow>
                  <SettingRow htmlFor="opt-force" title="Overwrite existing exports" hint="Off: exports that already exist are skipped.">
                    <Switch id="opt-force" checked={s.force} onCheckedChange={(v) => set({ force: v })} />
                  </SettingRow>
                </>
              )}

              <Button
                variant="ghost"
                size="sm"
                className="text-muted-foreground"
                onClick={() => {
                  reset();
                  toast.success("Settings reset");
                }}
              >
                <RotateCcw /> Reset all settings
              </Button>
            </div>
          </CollapsibleContent>
        </Collapsible>
    </>
  );
}

const SUBTITLE = isDesktop ? "Used for recordings you add next" : "Used for uploads that finish next";

/** Wide screens: a panel on the right. */
export function SettingsPanel() {
  return (
    <aside className="hidden w-[360px] shrink-0 flex-col border-l bg-sidebar/40 min-[900px]:flex">
      <div className="flex h-16 shrink-0 items-center border-b px-5">
        <div>
          <h2 className="text-sm font-semibold">Export settings</h2>
          <p className="text-xs text-muted-foreground">{SUBTITLE}</p>
        </div>
      </div>
      <ScrollArea className="min-h-0 flex-1">
        <SettingsBody />
      </ScrollArea>
    </aside>
  );
}

/** Narrow screens (phones): the same settings in a drawer. */
export function SettingsSheet() {
  const open = useStore((x) => x.settingsOpen);
  return (
    <Sheet open={open} onOpenChange={(v) => useStore.setState({ settingsOpen: v })}>
      <SheetContent side="right" className="w-full gap-0 p-0 sm:max-w-[400px]">
        <SheetHeader className="border-b">
          <SheetTitle>Export settings</SheetTitle>
          <SheetDescription>{SUBTITLE}</SheetDescription>
        </SheetHeader>
        <ScrollArea className="min-h-0 flex-1">
          <SettingsBody />
        </ScrollArea>
      </SheetContent>
    </Sheet>
  );
}

/** Auto clips: Claude picks the best moments from the transcript; the clip hotkey marks more. */
function ClipsSection({ whisper }: { whisper: boolean }) {
  const s = useStore((x) => x.settings);
  const set = useStore((x) => x.setSettings);
  const [key, setKey] = useState<"env" | "saved" | "none" | null>(null);
  useEffect(() => {
    if (isDesktop) backend.clipKeyStatus().then(setKey, () => setKey(null));
  }, []);
  const on = s.clips && whisper;
  return (
    <Section title="Clips" badge="new">
      <SettingRow
        htmlFor="opt-clips"
        disabled={!whisper}
        title={
          <span className="flex items-center gap-1.5">
            <Sparkles className="size-3.5 text-muted-foreground" /> Auto clips
          </span>
        }
        hint={
          whisper
            ? "The best moments as vertical clips of their own, titled at the top. Claude picks them from what you say (only the words are sent); moments you mark while recording are always clipped."
            : "Unavailable: clips are picked from the transcript, and whisper.cpp or its model is missing (see System)."
        }
      >
        <Switch id="opt-clips" checked={on} disabled={!whisper} onCheckedChange={(v) => set({ clips: v })} />
      </SettingRow>
      {on && (
        <SubControl>
          <div className="space-y-2">
            <div className="flex items-center justify-between gap-3">
              <Label className="text-xs text-muted-foreground">Clips Claude picks</Label>
              <Select value={String(s.clip_count)} onValueChange={(v) => set({ clip_count: Number(v) })}>
                <SelectTrigger size="sm" className="w-36 text-xs">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {[
                    [0, "None, marked only"],
                    [1, "Up to 1"],
                    [3, "Up to 3"],
                    [5, "Up to 5"],
                    [8, "Up to 8"],
                  ].map(([v, l]) => (
                    <SelectItem key={v} value={String(v)}>
                      {l}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>
            <div className="flex items-center justify-between gap-3">
              <Label className="text-xs text-muted-foreground">Length</Label>
              <Select value={s.clip_len} onValueChange={(v) => set({ clip_len: v })}>
                <SelectTrigger size="sm" className="w-36 text-xs">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {[
                    ["15-30", "15 to 30 s"],
                    ["20-60", "20 to 60 s"],
                    ["30-90", "30 to 90 s"],
                    ["60-180", "1 to 3 min"],
                  ].map(([v, l]) => (
                    <SelectItem key={v} value={v}>
                      {l}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>
            <div className="flex items-center justify-between gap-3">
              <Label className="text-xs text-muted-foreground">Clip hotkey keeps</Label>
              <Select value={String(s.clip_replay)} onValueChange={(v) => set({ clip_replay: Number(v) })}>
                <SelectTrigger size="sm" className="w-36 text-xs">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {[
                    [15, "Last 15 s"],
                    [30, "Last 30 s"],
                    [60, "Last 60 s"],
                    [90, "Last 90 s"],
                  ].map(([v, l]) => (
                    <SelectItem key={v} value={String(v)}>
                      {l}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>
            {s.clip_count > 0 && key === "none" && (
              <p className="text-xs text-destructive">Add a Claude API key under System so Claude can pick clips. Until then only marked moments are clipped.</p>
            )}
            {s.clip_count > 0 && !isDesktop && (
              <p className="text-xs text-muted-foreground">Claude picks clips when the server has ANTHROPIC_API_KEY set.</p>
            )}
          </div>
        </SubControl>
      )}
    </Section>
  );
}

/** One line describing the current settings, for the button that opens the drawer. */
export function useSettingsBrief(): string {
  const s = useStore((x) => x.settings);
  const whisper = useStore((x) => x.caps.whisper);
  const bits = [s.presets.map((p) => PLATFORMS.find((x) => x.id === p)?.name).join(" + ") || "no platform"];
  if (s.captions && whisper) bits.push("captions");
  if (s.cut_silence) bits.push("cut pauses");
  if (s.split) bits.push("parts");
  if (s.clips && whisper) bits.push("clips");
  return bits.join(", ");
}

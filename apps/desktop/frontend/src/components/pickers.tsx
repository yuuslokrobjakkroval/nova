// Small shared choosers: how the auto-zoom looks, and what happens to the voice.

import { Box, Square, ZoomIn } from "lucide-react";

import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { SettingRow } from "@/components/bits";
import { useStore, type Noise, type ZoomLook } from "@/lib/store";

const ITEM = "flex-1 gap-1.5 text-xs data-[state=on]:bg-primary/12 data-[state=on]:text-primary";

const ZOOM_HELP: Record<ZoomLook, string> = {
  off: "No zooming: the whole recording all the time.",
  "2d": "Zooms straight in where you click and follows the cursor.",
  "3d": "Zooms in and leans the recording a little toward where you click, then lies flat again.",
};

/** Off / 2D / 3D. */
export function ZoomLookPicker({ onChange }: { onChange?: (v: ZoomLook) => void }) {
  const look = useStore((s) => s.settings.zoom_look);
  const set = useStore((s) => s.setSettings);
  return (
    <div className="space-y-2">
      <div className="flex items-center justify-between gap-3">
        <Label className="text-sm">Zoom</Label>
        <ToggleGroup
          type="single"
          variant="outline"
          size="sm"
          spacing={0}
          className="w-52"
          value={look}
          onValueChange={(v) => {
            if (!v) return;
            set({ zoom_look: v as ZoomLook });
            onChange?.(v as ZoomLook);
          }}
        >
          <ToggleGroupItem value="off" className={ITEM}>
            <Square /> Off
          </ToggleGroupItem>
          <ToggleGroupItem value="2d" className={ITEM}>
            <ZoomIn /> 2D
          </ToggleGroupItem>
          <ToggleGroupItem value="3d" className={ITEM}>
            <Box /> 3D
          </ToggleGroupItem>
        </ToggleGroup>
      </div>
      <p className="text-xs text-muted-foreground">{ZOOM_HELP[look]}</p>
    </div>
  );
}

const NOISE_HELP: Record<Noise, string> = {
  off: "Your voice as recorded.",
  standard: "Removes rumble, electrical hum and steady hiss. Quick.",
  ai: "DeepFilterNet removes keyboard clicks, fans, traffic and other background noise too, on your computer. Takes a little longer to export.",
};

/** Noise suppression (None / Standard / AI) and echo cancellation, like a voice chat app's. */
export function VoicePicker() {
  const s = useStore((x) => x.settings);
  const set = useStore((x) => x.setSettings);
  return (
    <div className="space-y-4">
      <div className="space-y-2">
        <div className="flex items-center justify-between gap-3">
          <Label className="text-sm">Noise suppression</Label>
          <ToggleGroup
            type="single"
            variant="outline"
            size="sm"
            spacing={0}
            className="w-52"
            value={s.noise}
            onValueChange={(v) => v && set({ noise: v as Noise, clean_audio: v !== "off" })}
          >
            <ToggleGroupItem value="off" className={ITEM}>
              None
            </ToggleGroupItem>
            <ToggleGroupItem value="standard" className={ITEM}>
              Standard
            </ToggleGroupItem>
            <ToggleGroupItem value="ai" className={ITEM}>
              AI
            </ToggleGroupItem>
          </ToggleGroup>
        </div>
        <p className="text-xs text-muted-foreground">{NOISE_HELP[s.noise]}</p>
      </div>
      <SettingRow
        htmlFor="opt-echo"
        title="Echo cancellation"
        hint="Removes the sound from your speakers that your microphone picked up. Works on recordings made with Scaler; nothing changes with headphones."
      >
        <Switch id="opt-echo" checked={s.echo_cancel} onCheckedChange={(echo_cancel) => set({ echo_cancel })} />
      </SettingRow>
    </div>
  );
}

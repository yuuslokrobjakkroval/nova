// Small shared choosers: how the auto-zoom looks, and what happens to the voice.

import SegmentedControl from "@/components/arc/segmented-control/segmented-control";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { SettingRow } from "@/components/bits";
import { useStore, type Noise, type ZoomLook } from "@/lib/store";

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
        <SegmentedControl
          label="Zoom"
          options={[
            { value: "off", label: "Off" },
            { value: "2d", label: "2D" },
            { value: "3d", label: "3D" },
          ]}
          value={look}
          onValueChange={(v) => {
            set({ zoom_look: v as ZoomLook });
            onChange?.(v as ZoomLook);
          }}
        />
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
          <SegmentedControl
            label="Noise suppression"
            options={[
              { value: "off", label: "None" },
              { value: "standard", label: "Standard" },
              { value: "ai", label: "AI" },
            ]}
            value={s.noise}
            onValueChange={(v) => set({ noise: v as Noise, clean_audio: v !== "off" })}
          />
        </div>
        <p className="text-xs text-muted-foreground">{NOISE_HELP[s.noise]}</p>
      </div>
      <SettingRow
        htmlFor="opt-echo"
        title="Echo cancellation"
        hint="Removes the sound from your speakers that your microphone picked up. Works on recordings made with NovaScreen; nothing changes with headphones."
      >
        <Switch id="opt-echo" checked={s.echo_cancel} onCheckedChange={(echo_cancel) => set({ echo_cancel })} />
      </SettingRow>
    </div>
  );
}

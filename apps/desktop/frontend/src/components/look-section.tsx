// "Look" settings: what is behind the recording, padding, corners, shadow, click rings.
// The preview mirrors what the renderer (scaler-core render.rs) draws.

import { Check, Sparkles } from "lucide-react";

import { Label } from "@/components/ui/label";
import { Slider } from "@/components/ui/slider";
import { Switch } from "@/components/ui/switch";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { SettingRow } from "@/components/bits";
import { COLORS, GRADIENTS, backdropCss, backdropName } from "@/lib/look";
import { useStore } from "@/lib/store";
import { cn } from "@/lib/utils";

/** A pretend screen recording: a dark app with a sidebar and some lines. */
function FakeScreen() {
  return (
    <div className="flex size-full bg-[#15171c]">
      <div className="w-[22%] space-y-[6%] border-r border-white/5 p-[4%]">
        {[70, 55, 80, 60].map((w, i) => (
          <div key={i} className="h-[3px] rounded-full bg-white/20" style={{ width: `${w}%` }} />
        ))}
      </div>
      <div className="flex-1 space-y-[5%] p-[5%]">
        <div className="h-[5px] w-1/2 rounded-full bg-white/50" />
        {[90, 75, 85].map((w, i) => (
          <div key={i} className="h-[3px] rounded-full bg-white/15" style={{ width: `${w}%` }} />
        ))}
        <div className="h-[28%] rounded-[3px] bg-emerald-400/15" />
      </div>
    </div>
  );
}

function Frame({ ratio, width, aspect }: { ratio: string; width: string; aspect: number }) {
  const s = useStore((x) => x.settings);
  // Same maths as style.rs Layout::new, in percentages of the frame.
  const [fw, fh] = ratio === "16/9" ? [16, 9] : [9, 16];
  const pad = s.padding * Math.min(fw, fh);
  const aw = fw - 2 * pad,
    ah = fh - 2 * pad;
  const [w, h] = aw / ah > aspect ? [ah * aspect, ah] : [aw, aw / aspect];
  const radius = s.corners * Math.min(w, h);
  return (
    <div className="relative overflow-hidden rounded-md border" style={{ aspectRatio: ratio, width, background: backdropCss(s.backdrop) }}>
      {s.backdrop === "blur" && <div className="absolute inset-0 backdrop-blur-sm" />}
      <div
        className="absolute overflow-hidden"
        style={{
          left: `${((fw - w) / 2 / fw) * 100}%`,
          top: `${((fh - h) / 2 / fh) * 100}%`,
          width: `${(w / fw) * 100}%`,
          height: `${(h / fh) * 100}%`,
          borderRadius: `${(radius / w) * 100}% / ${(radius / h) * 100}%`,
          boxShadow: s.padding > 0 && s.shadow > 0 ? `0 ${0.6 + s.shadow}px ${4 + s.shadow * 8}px rgba(0,0,0,${0.25 + s.shadow * 0.45})` : undefined,
        }}
      >
        <FakeScreen />
        {s.click_rings && <span className="absolute top-[38%] left-[58%] aspect-square w-[9%] min-w-2 rounded-full border border-white/90 bg-white/15" />}
      </div>
    </div>
  );
}

function Swatch({ value, label }: { value: string; label: string }) {
  const s = useStore((x) => x.settings);
  const set = useStore((x) => x.setSettings);
  const on = s.backdrop === value;
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          type="button"
          onClick={() => set({ backdrop: value })}
          aria-label={label}
          aria-pressed={on}
          className={cn("relative grid size-7 place-items-center rounded-md border transition hover:scale-105", on ? "ring-2 ring-primary ring-offset-2 ring-offset-background" : "border-white/10")}
          style={{ background: backdropCss(value) }}
        >
          {value === "blur" && <Sparkles className="size-3.5 text-white/70" />}
          {on && value !== "blur" && <Check className="size-3.5 text-white drop-shadow" />}
        </button>
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  );
}

function Field({ label, display, value, min, max, step, onChange }: { label: string; display: string; value: number; min: number; max: number; step: number; onChange: (v: number) => void }) {
  return (
    <div className="space-y-2">
      <div className="flex items-center justify-between text-sm">
        <Label>{label}</Label>
        <span className="font-mono text-xs tabular-nums text-muted-foreground">{display}</span>
      </div>
      <Slider value={[value]} min={min} max={max} step={step} onValueChange={([v]) => onChange(v)} />
    </div>
  );
}

export function LookSection() {
  const s = useStore((x) => x.settings);
  const set = useStore((x) => x.setSettings);
  const pct = (v: number) => (v === 0 ? "off" : `${Math.round(v * 100)}%`);

  return (
    <div className="space-y-4">
      <div className="flex items-end justify-center gap-3 rounded-lg bg-muted/30 p-3">
        <Frame ratio="16/9" width="62%" aspect={16 / 9} />
        <Frame ratio="9/16" width="20%" aspect={Number(s.window_aspect) || 1} />
      </div>

      <div className="space-y-2">
        <div className="flex items-center justify-between text-sm">
          <Label>Background</Label>
          <span className="text-xs text-muted-foreground">{backdropName(s.backdrop)}</span>
        </div>
        <div className="flex flex-wrap gap-2">
          <Swatch value="blur" label="Blurred screen" />
          {GRADIENTS.map((g) => (
            <Swatch key={g.id} value={g.id} label={g.name} />
          ))}
        </div>
        <div className="flex flex-wrap gap-2">
          {COLORS.map((c) => (
            <Swatch key={c} value={c} label={c} />
          ))}
        </div>
      </div>

      <Field label="Padding" display={pct(s.padding)} value={s.padding} min={0} max={0.12} step={0.01} onChange={(padding) => set({ padding })} />
      <Field label="Rounded corners" display={s.corners === 0 ? "off" : `${(s.corners * 100).toFixed(1)}%`} value={s.corners} min={0} max={0.08} step={0.005} onChange={(corners) => set({ corners })} />
      <div className={cn(s.padding === 0 && "opacity-50")}>
        <Field label="Shadow" display={pct(s.shadow)} value={s.shadow} min={0} max={1} step={0.05} onChange={(shadow) => set({ shadow })} />
      </div>

      <SettingRow htmlFor="opt-rings" title="Ring on clicks" hint="A ring grows where you click, so viewers see what you pressed. Needs a cursor log.">
        <Switch id="opt-rings" checked={s.click_rings} onCheckedChange={(click_rings) => set({ click_rings })} />
      </SettingRow>
      <SettingRow htmlFor="opt-style-all" title="YouTube and Discord too" hint="Same look and auto-zoom there. Off: those exports are the plain recording, scaled.">
        <Switch id="opt-style-all" checked={s.style_all} onCheckedChange={(style_all) => set({ style_all })} />
      </SettingRow>
    </div>
  );
}

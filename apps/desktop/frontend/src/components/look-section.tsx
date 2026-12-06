// "Look" settings: what is behind the recording, padding, corners, shadow, click effects,
// the drawn cursor.
// The preview mirrors what the renderer (scaler-core render.rs) draws.

import { Check, Sparkles } from "lucide-react";

import { Label } from "@/components/ui/label";
import SegmentedControl from "@/components/arc/segmented-control/segmented-control";
import { Slider } from "@/components/arc/slider/slider";
import { Switch } from "@/components/ui/switch";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { SettingRow } from "@/components/bits";
import { CLICK_RGB, COLORS, GRADIENTS, backdropCss, backdropName } from "@/lib/look";
import { useEditor } from "@/lib/editor";
import { useStore, type ClickColor, type ClickEffect, type CursorSize } from "@/lib/store";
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
        {s.click_rings && <ClickMark effect={s.click_effect} color={s.click_color} />}
        {s.cursor_size !== "off" && <CursorMark size={s.cursor_size} />}
      </div>
    </div>
  );
}

/** The click effect in the small previews. */
function ClickMark({ effect, color }: { effect: ClickEffect; color: ClickColor }) {
  const c = CLICK_RGB[color].join(",");
  const at = "absolute top-[38%] left-[58%] aspect-square -translate-x-1/2 -translate-y-1/2 rounded-full";
  if (effect === "dot") return <span className={cn(at, "w-[6%] min-w-1.5")} style={{ background: `rgba(${c},0.7)`, boxShadow: "0 0 0 1px rgba(0,0,0,0.25)" }} />;
  return (
    <>
      <span className={cn(at, "w-[9%] min-w-2 border")} style={{ borderColor: `rgba(${c},0.9)`, background: `rgba(${c},0.15)` }} />
      {effect === "ripple" && <span className={cn(at, "w-[14%] min-w-3 border")} style={{ borderColor: `rgba(${c},0.45)` }} />}
    </>
  );
}

/** A small arrow at the click mark, sized like the chosen cursor. */
function CursorMark({ size }: { size: CursorSize }) {
  const w = { off: 0, normal: 4, large: 6, xl: 8 }[size];
  return (
    <svg viewBox="-1.2 -1.2 14 21.5" className="absolute top-[38%] left-[58%]" style={{ width: `${w}%`, minWidth: w * 1.5 }} aria-hidden>
      <path d="M0 0 L0 16.5 L3.9 12.8 L6.4 18.6 L8.9 17.5 L6.4 11.8 L11.6 11.8 Z" fill="white" stroke="#111" strokeWidth="1.6" strokeLinejoin="round" />
    </svg>
  );
}

const CURSOR_HELP: Record<CursorSize, string> = {
  off: "No cursor in the video.",
  normal: "A smooth cursor about the size you see on screen.",
  large: "A bigger cursor, easier to follow on a phone.",
  xl: "A very big cursor, for small screens and fast moves.",
};

/** Off / Normal / Large / XL, for recordings made with "Scaler draws the cursor". */
function CursorPicker() {
  const size = useStore((x) => x.settings.cursor_size);
  const set = useStore((x) => x.setSettings);
  // In the editor: whether the open recording's cursor can be changed at all.
  const data = useEditor((e) => e.data);
  const own = data != null && !data.cursor_drawn;
  return (
    <div className="space-y-2">
      <div className="flex items-center justify-between gap-3">
        <Label className="text-sm">Cursor</Label>
        <SegmentedControl
          label="Cursor"
          options={[
            { value: "off", label: "Off" },
            { value: "normal", label: "Normal" },
            { value: "large", label: "Large" },
            { value: "xl", label: "XL" },
          ]}
          value={size}
          onValueChange={(v) => set({ cursor_size: v as CursorSize })}
        />
      </div>
      <p className="text-xs text-muted-foreground">
        {own
          ? "This recording has its cursor in the picture, so it stays as recorded. Record with “Scaler draws the cursor” on to change it."
          : `${CURSOR_HELP[size]} For recordings made with “Scaler draws the cursor” (Record page); others keep their own.`}
      </p>
    </div>
  );
}

const CLICK_HELP: Record<ClickEffect | "off", string> = {
  off: "Clicks are not marked.",
  ring: "A ring grows where you click, so viewers see what you pressed.",
  ripple: "Two rings spread out from each click, one after the other.",
  dot: "A soft dot appears where you click, like a fingertip.",
};

/** Off / Ring / Ripple / Dot, and the colour. */
function ClickEffectPicker() {
  const s = useStore((x) => x.settings);
  const set = useStore((x) => x.setSettings);
  const value = s.click_rings ? s.click_effect : "off";
  return (
    <div className="space-y-2">
      <div className="flex items-center justify-between gap-3">
        <Label className="text-sm">Clicks</Label>
        <SegmentedControl
          label="Click effect"
          options={[
            { value: "off", label: "Off" },
            { value: "ring", label: "Ring" },
            { value: "ripple", label: "Ripple" },
            { value: "dot", label: "Dot" },
          ]}
          value={value}
          onValueChange={(v) => set(v === "off" ? { click_rings: false } : { click_rings: true, click_effect: v as ClickEffect })}
        />
      </div>
      <p className="text-xs text-muted-foreground">
        {CLICK_HELP[value]}
        {s.click_rings && " Needs a cursor log."}
      </p>
      <div className={cn("flex items-center gap-2", !s.click_rings && "pointer-events-none opacity-40")}>
        <span className="mr-1 text-xs text-muted-foreground">Colour</span>
        {(Object.keys(CLICK_RGB) as ClickColor[]).map((c) => {
          const on = s.click_color === c;
          return (
            <button
              key={c}
              type="button"
              aria-label={c}
              aria-pressed={on}
              title={c[0].toUpperCase() + c.slice(1)}
              onClick={() => set({ click_color: c })}
              className={cn("size-6 rounded-full border border-black/20 transition hover:scale-110", on && "ring-2 ring-primary ring-offset-2 ring-offset-background")}
              style={{ background: `rgb(${CLICK_RGB[c].join(",")})` }}
            />
          );
        })}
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
  return <Slider label={label} value={value} min={min} max={max} step={step} format={() => display} onValueChange={onChange} />;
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

      <ClickEffectPicker />
      <CursorPicker />
      <SettingRow htmlFor="opt-style-all" title="YouTube and Discord too" hint="Same look and auto-zoom there. Off: those exports are the plain recording, scaled.">
        <Switch id="opt-style-all" checked={s.style_all} onCheckedChange={(style_all) => set({ style_all })} />
      </SettingRow>
    </div>
  );
}

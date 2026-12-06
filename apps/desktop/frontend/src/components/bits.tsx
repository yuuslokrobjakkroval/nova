// Small pieces used across screens.

import type * as React from "react";
import { cn } from "@/lib/utils";
import { platformName } from "@/lib/format";
import type { Platform } from "@/lib/types";

const PLATFORM_STYLE: Record<Platform, string> = {
  tiktok: "bg-tiktok/12 text-tiktok border-tiktok/25",
  youtube: "bg-youtube/12 text-youtube border-youtube/25",
  discord: "bg-discord/12 text-discord border-discord/25",
};

export function PlatformBadge({ p, className }: { p: Platform; className?: string }) {
  return (
    <span className={cn("inline-flex h-5 items-center rounded-full border px-2 text-[11px] font-medium", PLATFORM_STYLE[p], className)}>
      {platformName(p)}
    </span>
  );
}

export type Tone = "ok" | "warn" | "bad" | "rec" | "info" | "off";

const DOT: Record<Tone, string> = {
  ok: "bg-success",
  warn: "bg-warning",
  bad: "bg-destructive",
  rec: "bg-tiktok",
  info: "bg-primary",
  off: "bg-muted-foreground/40",
};

export function Dot({ tone, pulse, className }: { tone: Tone; pulse?: boolean; className?: string }) {
  return (
    <span className={cn("relative inline-flex size-2 shrink-0", className)}>
      {pulse && <span className={cn("absolute inset-0 animate-ping rounded-full opacity-60", DOT[tone])} />}
      <span className={cn("relative inline-flex size-2 rounded-full", DOT[tone])} />
    </span>
  );
}

const PILL: Record<Tone, string> = {
  ok: "bg-success/10 text-success border-success/20",
  warn: "bg-warning/10 text-warning border-warning/20",
  bad: "bg-destructive/10 text-destructive border-destructive/20",
  rec: "bg-tiktok/10 text-tiktok border-tiktok/20",
  info: "bg-primary/10 text-primary border-primary/20",
  off: "bg-muted text-muted-foreground border-border",
};

export function Pill({ tone, children, className, pulse }: { tone: Tone; children: React.ReactNode; className?: string; pulse?: boolean }) {
  return (
    <span className={cn("inline-flex h-6 items-center gap-1.5 rounded-full border px-2.5 text-xs font-medium", PILL[tone], className)}>
      <Dot tone={tone} pulse={pulse} />
      {children}
    </span>
  );
}

/** Page header: title, one-line description, actions on the right. */
export function PageHeader({ title, description, children }: { title: string; description?: React.ReactNode; children?: React.ReactNode }) {
  return (
    <header className="flex h-16 shrink-0 items-center gap-3 border-b px-4 sm:gap-4 sm:px-6">
      <div className="min-w-0 flex-1">
        <h1 className="truncate text-base font-semibold tracking-tight">{title}</h1>
        {description && <p className="truncate text-xs text-muted-foreground">{description}</p>}
      </div>
      {children && <div className="flex items-center gap-2">{children}</div>}
    </header>
  );
}

/** A labelled row with a control on the right (switches, selects). */
export function SettingRow({
  title,
  hint,
  children,
  htmlFor,
  disabled,
}: {
  title: React.ReactNode;
  hint?: React.ReactNode;
  children: React.ReactNode;
  htmlFor?: string;
  disabled?: boolean;
}) {
  return (
    <div className={cn("flex items-start gap-3", disabled && "opacity-60")}>
      <label htmlFor={htmlFor} className="min-w-0 flex-1 cursor-pointer">
        <div className="text-sm font-medium leading-5">{title}</div>
        {hint && <div className="text-xs leading-snug text-muted-foreground">{hint}</div>}
      </label>
      <div className="shrink-0 pt-0.5">{children}</div>
    </div>
  );
}

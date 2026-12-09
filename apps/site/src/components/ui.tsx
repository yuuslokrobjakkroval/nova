import { useState, type ReactNode } from 'react'
import { RELEASES_URL, type Release } from 'src/lib/release'
import { cn } from 'src/lib/utils'

const base =
  'inline-flex items-center justify-center gap-2.5 whitespace-nowrap rounded-[10px] font-semibold no-underline transition active:translate-y-px'
const sizes = { sm: 'px-3.5 py-[7px] text-sm', lg: 'px-6 py-3.5 text-base' }
const variants = {
  primary:
    'bg-primary text-primary-foreground shadow-[0_6px_24px_-8px_rgb(60_200_180/0.55)] hover:bg-primary-hover hover:shadow-[0_10px_30px_-8px_rgb(60_200_180/0.7)]',
  ghost:
    'border border-border bg-white/[0.02] text-foreground hover:border-foreground/20 hover:bg-white/[0.06]',
}

export function ButtonLink({
  href,
  size = 'lg',
  variant = 'primary',
  external,
  download,
  children,
}: {
  href: string
  size?: keyof typeof sizes
  variant?: keyof typeof variants
  external?: boolean
  download?: boolean
  children: ReactNode
}) {
  return (
    <a
      href={href}
      className={cn(base, sizes[size], variants[variant])}
      {...(external ? { target: '_blank', rel: 'noopener' } : {})}
      {...(download ? { download: '' } : {})}
    >
      {children}
    </a>
  )
}

/** Links straight to the installer once GitHub has answered, to the releases page before that. */
export function DownloadButton({
  release,
  size = 'lg',
  children,
}: {
  release: Release | null
  size?: keyof typeof sizes
  children: ReactNode
}) {
  return (
    <ButtonLink href={release?.url ?? RELEASES_URL} size={size} download={!!release}>
      {children}
    </ButtonLink>
  )
}

export function Chip({ platform }: { platform: 'tiktok' | 'youtube' | 'discord' }) {
  const look = {
    tiktok: 'text-tiktok bg-tiktok/10',
    youtube: 'text-youtube bg-youtube/10',
    discord: 'text-discord bg-discord/10',
  }[platform]
  const label = { tiktok: 'TikTok', youtube: 'YouTube', discord: 'Discord' }[platform]
  return (
    <span className={cn('inline-block rounded-full px-2.5 py-0.5 text-xs font-semibold', look)}>
      {label}
    </span>
  )
}

export function CopyButton({ text }: { text: string }) {
  const [copied, setCopied] = useState(false)
  return (
    <button
      type="button"
      aria-label="Copy the command"
      className="ml-2 cursor-pointer rounded-[7px] border border-border px-2.5 py-1 text-xs font-medium text-muted-foreground hover:text-foreground"
      onClick={async () => {
        try {
          await navigator.clipboard.writeText(text)
          setCopied(true)
          setTimeout(() => setCopied(false), 1500)
        } catch {
          /* clipboard blocked; the command is on screen to copy by hand */
        }
      }}
    >
      {copied ? 'Copied' : 'Copy'}
    </button>
  )
}

export function SectionTitle({ title, sub }: { title: string; sub?: string }) {
  return (
    <>
      <h2 className="text-center text-[clamp(30px,4vw,42px)] font-bold leading-tight">{title}</h2>
      {sub && (
        <p className="mx-auto mt-3.5 max-w-[620px] text-center text-[17px] text-muted-foreground">
          {sub}
        </p>
      )}
    </>
  )
}

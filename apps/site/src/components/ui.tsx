import { Button, buttonVariants, Chip } from '@heroui/react'
import { useState, type ReactNode } from 'react'
import { RELEASES_URL, type Release } from 'src/lib/release'
import { cn } from 'src/lib/utils'

type Size = 'sm' | 'lg'

/** The teal glow under the primary buttons. */
const glow =
  'shadow-[0_6px_24px_-8px_rgb(60_200_180/0.55)] hover:shadow-[0_10px_30px_-8px_rgb(60_200_180/0.7)]'

/**
 * A link that looks like a HeroUI Button. The download buttons must be real <a> elements (so the
 * browser downloads the installer and the link works without JavaScript), so this styles an anchor
 * with HeroUI's `buttonVariants` rather than rendering a <Button>.
 */
export function ButtonLink({
  href,
  size = 'lg',
  variant = 'primary',
  external,
  download,
  children,
}: {
  href: string
  size?: Size
  variant?: 'primary' | 'outline'
  external?: boolean
  download?: boolean
  children: ReactNode
}) {
  return (
    <a
      href={href}
      className={cn(
        buttonVariants({ size, variant }),
        'gap-2.5 font-semibold no-underline',
        size === 'lg' && 'px-6',
        variant === 'primary' && glow,
      )}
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
  size?: Size
  children: ReactNode
}) {
  return (
    <ButtonLink href={release?.url ?? RELEASES_URL} size={size} download={!!release}>
      {children}
    </ButtonLink>
  )
}

const platforms = {
  tiktok: { label: 'TikTok', look: 'bg-tiktok/10 text-tiktok' },
  youtube: { label: 'YouTube', look: 'bg-youtube/10 text-youtube' },
  discord: { label: 'Discord', look: 'bg-discord/10 text-discord' },
}

/** A platform label: HeroUI Chip, tinted in the platform's colour, no border. */
export function PlatformChip({ platform }: { platform: keyof typeof platforms }) {
  const p = platforms[platform]
  return (
    <Chip size="sm" variant="soft" className={cn('font-semibold', p.look)}>
      {p.label}
    </Chip>
  )
}

export function CopyButton({ text }: { text: string }) {
  const [copied, setCopied] = useState(false)
  return (
    <Button
      size="sm"
      variant="outline"
      aria-label="Copy the command"
      className="ml-2 align-middle"
      onPress={async () => {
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
    </Button>
  )
}

/**
 * A section's heading: a numbered label, a large left-aligned title and an optional line of
 * context. The context sits to the right of the title on wide screens, or under it when `stacked`
 * (for a heading that has a column of its own).
 */
export function SectionHeader({
  index,
  label,
  title,
  sub,
  stacked,
  className,
}: {
  index: string
  label: string
  title: string
  sub?: string
  stacked?: boolean
  className?: string
}) {
  return (
    <div
      className={cn(
        'grid gap-5',
        !stacked && 'lg:grid-cols-[1fr_minmax(0,400px)] lg:items-end lg:gap-16',
        className,
      )}
    >
      <div>
        <p className="font-mono text-[13px] tracking-[0.08em] text-accent uppercase">
          {index} · {label}
        </p>
        <h2 className="mt-4 text-[clamp(32px,4.6vw,52px)] leading-[1.08] font-bold tracking-[-0.03em] text-balance">
          {title}
        </h2>
      </div>
      {sub && <p className="max-w-[520px] text-[17px] text-pretty text-muted">{sub}</p>}
    </div>
  )
}

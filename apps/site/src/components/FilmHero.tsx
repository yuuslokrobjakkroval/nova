import { Button } from '@heroui/react'
import { useEffect, useRef, useState, type ReactNode } from 'react'
import { icons } from 'src/components/icons'
import { cn } from 'src/lib/utils'

/**
 * The hero, after the shadcncraft `hero-48` block: a large headline with the copy and actions
 * under it, then a wide stage that plays a muted film loop with a sound button and a thin line that
 * follows the loop. The film starts silent; reduced motion rests on a still. Until there is a film
 * (or if it fails to load), `fallback` plays on the stage instead and the line follows its 9 s loop.
 */
export function FilmHero({
  eyebrow,
  title,
  body,
  actions,
  footnote,
  caption,
  videoSrc,
  posterSrc,
  stillAt = 4,
  videoLabel,
  fallback,
}: {
  eyebrow?: ReactNode
  title: ReactNode
  body: ReactNode
  /** The buttons under the copy. */
  actions: ReactNode
  /** Small print under the buttons. */
  footnote?: ReactNode
  /** One line under the stage, beside the controls. */
  caption: ReactNode
  /** A short loop served from this site (the CSP allows only this origin). */
  videoSrc: string
  /** Still shown before the film loads and when motion is reduced. */
  posterSrc?: string
  /** Seconds into the film to rest on when motion is reduced and there is no poster. */
  stillAt?: number
  /** What the film shows, for screen readers. */
  videoLabel: string
  /** Shown in place of the film when there is none: an element with 9 s CSS animations. */
  fallback: ReactNode
}) {
  const videoRef = useRef<HTMLVideoElement>(null)
  const barRef = useRef<HTMLSpanElement>(null)
  const [muted, setMuted] = useState(true)
  const [playing, setPlaying] = useState(false)
  const [film, setFilm] = useState(true)

  // The film plays on its own unless the visitor prefers reduced motion; then it rests on a frame
  // from inside the film, not a blank opening frame, and waits for the play button.
  useEffect(() => {
    const video = videoRef.current
    if (!video) return
    if (!window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
      video.play().catch(() => setPlaying(false))
      return
    }
    if (posterSrc) return
    const rest = () => {
      video.currentTime = Math.min(stillAt, video.duration || stillAt)
      if (barRef.current && video.duration) {
        barRef.current.style.transform = `scaleX(${video.currentTime / video.duration})`
      }
    }
    if (video.readyState >= 1) rest()
    else video.addEventListener('loadedmetadata', rest, { once: true })
    return () => video.removeEventListener('loadedmetadata', rest)
  }, [posterSrc, stillAt])

  // The line under the stage follows the loop while the film plays.
  useEffect(() => {
    if (!playing) return
    let frame = requestAnimationFrame(function tick() {
      const video = videoRef.current
      if (barRef.current && video?.duration) {
        barRef.current.style.transform = `scaleX(${video.currentTime / video.duration})`
      }
      frame = requestAnimationFrame(tick)
    })
    return () => cancelAnimationFrame(frame)
  }, [playing])

  const toggleSound = () => {
    const video = videoRef.current
    if (!video) return
    video.muted = !video.muted
    setMuted(video.muted)
    if (video.paused) video.play().catch(() => undefined)
  }

  return (
    <section className="hero-glow relative isolate overflow-hidden pt-28 pb-16 sm:pt-40 sm:pb-24">
      <div className="mx-auto w-[min(1120px,100%-40px)]">
        {eyebrow && (
          <p className="font-mono text-[13px] tracking-[0.08em] text-accent uppercase">{eyebrow}</p>
        )}
        <h1 className="mt-5 text-[clamp(40px,7vw,84px)] leading-[1.02] font-bold tracking-[-0.04em]">
          {title}
        </h1>
        <div className="mt-8 grid gap-8 lg:mt-10 lg:grid-cols-[1fr_auto] lg:items-end lg:gap-16">
          <p className="max-w-[560px] text-[clamp(17px,1.6vw,19px)] text-pretty text-muted">
            {body}
          </p>
          <div className="lg:text-right">
            <div className="flex flex-wrap gap-3 lg:justify-end">{actions}</div>
            {footnote && <div className="mt-4">{footnote}</div>}
          </div>
        </div>

        <figure className="relative mt-12 overflow-hidden rounded-[20px] border border-border bg-background-secondary sm:mt-20">
          {film ? (
            <video
              ref={videoRef}
              src={videoSrc}
              poster={posterSrc}
              aria-label={videoLabel}
              muted
              loop
              playsInline
              preload="auto"
              onPlay={() => setPlaying(true)}
              onPause={() => setPlaying(false)}
              onError={() => setFilm(false)}
              className="block aspect-video w-full object-cover"
            />
          ) : (
            // demo.css is unlayered, so the margin override needs !important to win.
            <div className="px-5 py-10 sm:px-10 sm:py-14 [&_.demo]:mt-0!">{fallback}</div>
          )}

          {/* Where the loop is: the stage's bottom edge. Without a film it runs on the fallback's
              9 s clock. */}
          <div aria-hidden className="h-px w-full bg-border" dir="ltr">
            <span
              ref={barRef}
              className={cn(
                'block h-full origin-left scale-x-0 bg-accent',
                !film && 'animate-[loop-line_9s_linear_infinite] motion-reduce:animate-none',
              )}
            />
          </div>

          <figcaption className="flex items-center gap-3 px-4 py-2.5 sm:px-5">
            <span className="text-[13px] text-muted">{caption}</span>
            {/* The sound control, once there is a film: it starts silent. */}
            <div className="ml-auto flex shrink-0 items-center gap-1.5">
              {film && (
                <Button
                  size="sm"
                  variant="outline"
                  onPress={toggleSound}
                  aria-pressed={!muted}
                  className="gap-2"
                >
                  {muted ? (
                    <span className="size-4 [&_svg]:size-full">{icons.soundOff}</span>
                  ) : (
                    // Three bars that move while the sound is on.
                    <span aria-hidden className="flex size-3.5 items-end justify-between">
                      {[0, 1, 2].map((bar) => (
                        <span
                          key={bar}
                          className={cn(
                            'w-[3px] origin-bottom rounded-full bg-current',
                            playing
                              ? 'h-full animate-[sound-bar_0.9s_ease-in-out_infinite] motion-reduce:animate-none'
                              : 'h-1.5',
                          )}
                          style={{ animationDelay: `${bar * -0.3}s` }}
                        />
                      ))}
                    </span>
                  )}
                  {muted ? 'Sound off' : 'Sound on'}
                </Button>
              )}
            </div>
          </figcaption>
        </figure>
      </div>
    </section>
  )
}

import { Accordion, Link } from '@heroui/react'
import { useMemo, type ReactNode } from 'react'
import { Demo } from 'src/components/Demo'
import { FilmHero } from 'src/components/FilmHero'
import { GitHubLogo, WindowsLogo } from 'src/components/icons'
import {
  ButtonLink,
  CopyButton,
  DownloadButton,
  PlatformChip,
  SectionHeader,
} from 'src/components/ui'
import { faq, features, outputs, steps } from 'src/content'
import { isWindows, RELEASES_URL, REPO_URL, useLatestRelease, type Release } from 'src/lib/release'
import { cn } from 'src/lib/utils'

const logo = `${import.meta.env.BASE_URL}logo.png`
/** The hero film: a short, silent-friendly screen recording in public/. Until it exists the hero
 *  plays the animated demo in its place. */
const film = `${import.meta.env.BASE_URL}hero.mp4`
const filmPoster = `${import.meta.env.BASE_URL}hero.jpg`
const wrap = 'mx-auto w-[min(1120px,100%-40px)]'
const section = 'py-[88px] sm:py-[120px]'

export default function App() {
  const release = useLatestRelease()
  return (
    <>
      <Nav release={release} />
      <main id="top">
        <Hero release={release} />
        <Outputs />
        <Features />
        <HowItWorks />
        <Requirements />
        <Faq />
        <FinalCta release={release} />
      </main>
      <Footer />
    </>
  )
}

// HeroUI's Navbar is a Pro (paid) component, so the header is plain markup with HeroUI links.
// A compact bar floating over the hero film, as in the shadcncraft hero-48 block.
function Nav({ release }: { release: Release | null }) {
  return (
    <header className="fixed inset-x-0 top-0 z-20 px-3 pt-3">
      <div className="mx-auto flex h-14 max-w-3xl items-center gap-6 rounded-[14px] border border-border bg-background/70 ps-4 pe-2 backdrop-blur-md backdrop-saturate-150">
        <a
          href="#top"
          className="inline-flex items-center gap-2.5 text-[17px] font-semibold no-underline"
        >
          <img src={logo} alt="" width={28} height={28} className="rounded-[7px]" />
          NovaScreen
        </a>
        <nav className="ml-auto hidden gap-5 text-sm md:flex">
          {[
            ['features', 'Features'],
            ['how', 'How it works'],
            ['requirements', 'Requirements'],
            ['faq', 'FAQ'],
          ].map(([id, label]) => (
            <Link
              key={id}
              href={`#${id}`}
              className="text-muted no-underline hover:text-foreground"
            >
              {label}
            </Link>
          ))}
        </nav>
        <div className="ml-auto md:ml-0">
          <DownloadButton release={release} size="sm">
            Download
          </DownloadButton>
        </div>
      </div>
    </header>
  )
}

function Hero({ release }: { release: Release | null }) {
  const notWindows = useMemo(() => !isWindows(), [])
  return (
    <FilmHero
      videoSrc={film}
      posterSrc={filmPoster}
      videoLabel="A screen recording turned into TikTok, YouTube and Discord videos by NovaScreen"
      fallback={<Demo />}
      eyebrow="Screen recorder and editor for Windows"
      caption="One recording in, a 9:16 video that zooms on every click out"
      title={
        <>
          Screen recordings,
          <br />
          <span className="text-grad">ready for every feed.</span>
        </>
      }
      body="Record a tutorial once. NovaScreen zooms in where you click, cleans up your voice, adds captions, and exports sharp videos for TikTok, YouTube and Discord on your own PC."
      actions={
        <>
          <DownloadButton release={release}>
            <WindowsLogo /> Download for Windows
          </DownloadButton>
          <ButtonLink href={REPO_URL} variant="outline" external>
            <GitHubLogo /> View on GitHub
          </ButtonLink>
        </>
      }
      footnote={
        <div className="text-[13px]">
          <p className="text-muted">
            Free · Windows 10 and 11 · 64-bit
            {release &&
              ` · Version ${release.version} · ${release.sizeMb} MB · Released ${release.date}`}
          </p>
          {notWindows && (
            <p className="mt-2 text-warning">
              NovaScreen runs on Windows. Open this page on your PC to install it.
            </p>
          )}
        </div>
      }
    />
  )
}

function Outputs() {
  return (
    <section className={section}>
      <div className={wrap}>
        <SectionHeader
          index="01"
          label="Outputs"
          title="One recording, three exports"
          sub="Tick the platforms you want. Each gets its own file, sized and encoded for where it is going."
        />
        <div className="mt-14 grid gap-x-10 md:grid-cols-3">
          {outputs.map((o) => (
            <div key={o.platform} className="border-t border-border pt-6 pb-8">
              <PlatformChip platform={o.platform} />
              <p className="mt-5 text-[clamp(28px,3.2vw,38px)] leading-none font-semibold tracking-[-0.03em]">
                {o.stat}
              </p>
              <p className="mt-3 text-[15px] leading-6 text-muted">{o.text}</p>
            </div>
          ))}
        </div>
      </div>
    </section>
  )
}

function Features() {
  return (
    <section id="features" className={cn(section, 'pt-0 sm:pt-0')}>
      <div className={wrap}>
        <SectionHeader
          index="02"
          label="Features"
          title="Everything a tutorial needs, done for you"
          sub="NovaScreen knows where your cursor was and when you clicked, so most of the editing happens before you open the editor."
        />
        <div className="mt-14 grid gap-x-10 sm:grid-cols-2 lg:grid-cols-3">
          {features.map((f) => (
            <article
              key={f.title}
              className="border-t border-border pt-6 pb-10 transition-colors duration-200 hover:border-foreground/20"
            >
              <div className="text-accent [&_svg]:size-6 sm:[&_svg]:size-8">{f.icon}</div>
              <h3 className="mt-5 text-lg leading-7 font-semibold">{f.title}</h3>
              <p className="mt-2 text-[15px] leading-6 text-muted">{f.text}</p>
            </article>
          ))}
        </div>
      </div>
    </section>
  )
}

function HowItWorks() {
  return (
    <section id="how" className={cn(section, 'border-y border-border bg-background-secondary')}>
      <div className={wrap}>
        <SectionHeader
          index="03"
          label="How it works"
          title="Three steps, one recording"
          sub="Record once, adjust what you want, then export for every platform you tick."
        />
        <ol className="mt-14 grid list-none gap-x-10 p-0 md:grid-cols-3">
          {steps.map((s, i) => (
            <li key={s.title} className="border-t border-border pt-6 pb-8">
              <span className="text-grad font-mono text-[clamp(44px,5vw,60px)] leading-none font-bold">
                {String(i + 1).padStart(2, '0')}
              </span>
              <h3 className="mt-6 text-2xl leading-8 font-semibold">{s.title}</h3>
              <p className="mt-2 text-[15px] leading-6 text-muted">{s.text}</p>
            </li>
          ))}
        </ol>
      </div>
    </section>
  )
}

function Requirements() {
  const rows: [string, ReactNode][] = [
    ['System', 'Windows 10 or 11, 64-bit'],
    [
      'FFmpeg',
      <>
        Required. Install it once from a terminal:
        <br />
        <code className="mt-2 inline-block rounded-[7px] border border-border bg-background px-2.5 py-1.5 font-mono text-[0.92em] text-foreground">
          winget install Gyan.FFmpeg
        </code>
        <CopyButton text="winget install Gyan.FFmpeg" />
      </>,
    ],
    ['Graphics', 'An NVIDIA GPU makes exports much faster. Without one, NovaScreen uses the CPU.'],
    ['Captions', 'Optional. The System page shows what is set up and what is missing.'],
  ]
  return (
    <section id="requirements" className={section}>
      <div className={cn(wrap, 'grid items-start gap-12 lg:grid-cols-[1fr_1.25fr] lg:gap-16')}>
        <SectionHeader
          stacked
          index="04"
          label="Requirements"
          title="What you need"
          sub="NovaScreen installs in a few seconds and updates itself when a new version is out. Your recordings and settings are kept."
          className="lg:sticky lg:top-28"
        />
        <dl className="m-0 divide-y divide-border border-y border-border">
          {rows.map(([label, value]) => (
            <div key={label} className="grid gap-1 py-6 sm:grid-cols-[130px_1fr] sm:gap-6">
              <dt className="font-semibold">{label}</dt>
              <dd className="m-0 text-muted">{value}</dd>
            </div>
          ))}
        </dl>
      </div>
    </section>
  )
}

function Faq() {
  return (
    <section id="faq" className={cn(section, 'border-y border-border bg-background-secondary')}>
      <div className={cn(wrap, 'grid items-start gap-12 lg:grid-cols-[1fr_1.25fr] lg:gap-16')}>
        <SectionHeader
          stacked
          index="05"
          label="FAQ"
          title="Questions"
          sub="What people ask before they install."
          className="lg:sticky lg:top-28"
        />
        <Accordion className="border-t border-border">
          {faq.map((item) => (
            <Accordion.Item key={item.q} id={item.q}>
              <Accordion.Heading>
                <Accordion.Trigger className="py-6 text-left text-[17px] font-semibold">
                  {item.q}
                  <Accordion.Indicator className="text-accent" />
                </Accordion.Trigger>
              </Accordion.Heading>
              <Accordion.Panel>
                <Accordion.Body className="pb-6 text-base text-muted">{item.a}</Accordion.Body>
              </Accordion.Panel>
            </Accordion.Item>
          ))}
        </Accordion>
      </div>
    </section>
  )
}

function FinalCta({ release }: { release: Release | null }) {
  return (
    <section className="hero-glow relative isolate overflow-hidden py-[120px] sm:py-[160px]">
      <div className={cn(wrap, 'flex flex-col items-start')}>
        <img
          src={logo}
          alt=""
          width={72}
          height={72}
          className="mb-8 size-14 rounded-[14px] shadow-[0_20px_60px_-15px_rgb(85_82_230/0.55)] sm:size-[72px] sm:rounded-[18px]"
        />
        <h2 className="max-w-[14ch] text-[clamp(40px,6.4vw,72px)] leading-[1.05] font-bold tracking-[-0.035em] text-balance">
          Make your next tutorial <span className="text-grad">look sharp.</span>
        </h2>
        <div className="mt-10 flex flex-wrap gap-3">
          <DownloadButton release={release}>
            <WindowsLogo /> Download for Windows
          </DownloadButton>
          <ButtonLink href={REPO_URL} variant="outline" external>
            <GitHubLogo /> View on GitHub
          </ButtonLink>
        </div>
        <p className="mt-4 text-[13px] text-muted">
          Free · {release ? `Version ${release.version}` : 'Latest version'} ·{' '}
          <Link
            href={release?.notesUrl ?? RELEASES_URL}
            target="_blank"
            rel="noopener"
            className="text-[13px] text-foreground underline"
          >
            Release notes
          </Link>
        </p>
      </div>
    </section>
  )
}

function Footer() {
  return (
    <footer className="border-t border-border py-8 text-[13px] text-muted">
      <div className={cn(wrap, 'flex flex-wrap items-center gap-x-[18px] gap-y-3')}>
        <span className="inline-flex items-center gap-2 text-sm font-semibold text-foreground">
          <img src={logo} alt="" width={20} height={20} className="rounded-[5px]" />
          NovaScreen
        </span>
        <span>Record, edit and export screen tutorials.</span>
        <div className="flex gap-5 sm:ml-auto">
          {[
            ['#features', 'Features'],
            ['#requirements', 'Requirements'],
            ['#faq', 'FAQ'],
          ].map(([href, label]) => (
            <Link
              key={href}
              href={href}
              className="text-[13px] text-muted no-underline hover:text-foreground"
            >
              {label}
            </Link>
          ))}
          <Link
            href={REPO_URL}
            target="_blank"
            rel="noopener"
            className="text-[13px] text-muted no-underline hover:text-foreground"
          >
            GitHub
          </Link>
        </div>
      </div>
    </footer>
  )
}

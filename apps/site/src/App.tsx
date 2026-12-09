import { useMemo, type ReactNode } from 'react'
import { Demo } from 'src/components/Demo'
import { GitHubLogo, WindowsLogo } from 'src/components/icons'
import { ButtonLink, Chip, CopyButton, DownloadButton, SectionTitle } from 'src/components/ui'
import { faq, features, outputs, steps } from 'src/content'
import { isWindows, RELEASES_URL, REPO_URL, useLatestRelease, type Release } from 'src/lib/release'
import { cn } from 'src/lib/utils'

const logo = `${import.meta.env.BASE_URL}logo.png`
const wrap = 'mx-auto w-[min(1120px,100%-40px)]'
const card = 'rounded-[14px] border border-border bg-card'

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

function Nav({ release }: { release: Release | null }) {
  return (
    <header className="sticky top-0 z-10 border-b border-border bg-background/70 backdrop-blur-md backdrop-saturate-150">
      <div className={cn(wrap, 'flex h-[60px] items-center gap-7')}>
        <a
          href="#top"
          className="inline-flex items-center gap-2.5 text-[17px] font-semibold no-underline"
        >
          <img src={logo} alt="" width={28} height={28} className="rounded-[7px]" />
          Castwell
        </a>
        <nav className="ml-auto hidden gap-6 text-sm md:flex">
          {[
            ['features', 'Features'],
            ['how', 'How it works'],
            ['requirements', 'Requirements'],
            ['faq', 'FAQ'],
          ].map(([id, label]) => (
            <a
              key={id}
              href={`#${id}`}
              className="text-muted-foreground no-underline hover:text-foreground"
            >
              {label}
            </a>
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
    <section className="hero-glow relative overflow-hidden pt-[60px] pb-[72px] text-center sm:pt-[88px]">
      <div className={wrap}>
        <h1 className="text-[clamp(40px,6.4vw,72px)] leading-[1.08] font-bold tracking-[-0.035em]">
          Screen recordings,
          <br />
          <span className="text-grad">ready for every feed.</span>
        </h1>
        <p className="mx-auto mt-5 max-w-[620px] text-[clamp(17px,2vw,19px)] text-muted-foreground">
          Record a tutorial once. Castwell zooms in where you click, cleans up your voice, adds
          captions, and exports sharp videos for TikTok, YouTube and Discord on your own PC.
        </p>
        <div className="mt-8 flex flex-wrap justify-center gap-3">
          <DownloadButton release={release}>
            <WindowsLogo /> Download for Windows
          </DownloadButton>
          <ButtonLink href={REPO_URL} variant="ghost" external>
            <GitHubLogo /> View on GitHub
          </ButtonLink>
        </div>
        <p className="mt-3.5 text-[13px] text-muted-foreground">
          Free · Windows 10 and 11 · 64-bit
          {release &&
            ` · Version ${release.version} · ${release.sizeMb} MB · Released ${release.date}`}
        </p>
        {notWindows && (
          <p className="mt-2 text-[13px] text-amber-300">
            Castwell runs on Windows. Open this page on your PC to install it.
          </p>
        )}
        <Demo />
      </div>
    </section>
  )
}

function Outputs() {
  return (
    <section className="pt-2 pb-10">
      <div className={cn(wrap, 'grid gap-4 md:grid-cols-3')}>
        {outputs.map((o) => (
          <div key={o.platform} className={cn(card, 'bg-muted p-[22px]')}>
            <Chip platform={o.platform} />
            <p className="mt-3 text-[15px] text-muted-foreground">
              <b className="font-semibold text-foreground">{o.lead}</b>
              {o.text}
            </p>
          </div>
        ))}
      </div>
    </section>
  )
}

function Features() {
  return (
    <section id="features" className="py-[72px] sm:py-24">
      <div className={wrap}>
        <SectionTitle
          title="Everything a tutorial needs, done for you"
          sub="Castwell knows where your cursor was and when you clicked, so most of the editing happens before you open the editor."
        />
        <div className="mt-[52px] grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
          {features.map((f) => (
            <article
              key={f.title}
              className={cn(
                card,
                'p-[26px] transition duration-200 hover:-translate-y-0.5 hover:border-foreground/20',
              )}
            >
              <div className="text-primary [&_svg]:size-6 sm:[&_svg]:size-8">{f.icon}</div>
              <h3 className="mt-[18px] mb-2 text-lg font-semibold">{f.title}</h3>
              <p className="text-[15px] text-muted-foreground">{f.text}</p>
            </article>
          ))}
        </div>
      </div>
    </section>
  )
}

function HowItWorks() {
  return (
    <section id="how" className="border-y border-border bg-muted py-[72px] sm:py-24">
      <div className={wrap}>
        <SectionTitle title="Three steps, one recording" />
        <ol className="mt-[52px] grid list-none gap-4 p-0 md:grid-cols-3">
          {steps.map((s, i) => (
            <li key={s.title} className={cn(card, 'p-7')}>
              <span className="bg-grad grid size-[34px] place-items-center rounded-full text-[15px] font-bold text-white">
                {i + 1}
              </span>
              <h3 className="mt-[18px] mb-2 text-xl font-semibold">{s.title}</h3>
              <p className="text-[15px] text-muted-foreground">{s.text}</p>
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
        <code className="mt-2 inline-block rounded-[7px] border border-border bg-[#0b0d12] px-2.5 py-1.5 font-mono text-[0.92em] text-foreground">
          winget install Gyan.FFmpeg
        </code>
        <CopyButton text="winget install Gyan.FFmpeg" />
      </>,
    ],
    ['Graphics', 'An NVIDIA GPU makes exports much faster. Without one, Castwell uses the CPU.'],
    ['Captions', 'Optional. The System page shows what is set up and what is missing.'],
  ]
  return (
    <section id="requirements" className="py-[72px] sm:py-24">
      <div className={cn(wrap, 'grid items-start gap-8 lg:grid-cols-[1fr_1.2fr] lg:gap-14')}>
        <div>
          <h2 className="text-[clamp(30px,4vw,42px)] font-bold leading-tight">What you need</h2>
          <p className="mt-3.5 max-w-[620px] text-[17px] text-muted-foreground">
            Castwell installs in a few seconds and updates itself when a new version is out. Your
            recordings and settings are kept.
          </p>
        </div>
        <dl className={cn(card, 'm-0 divide-y divide-border')}>
          {rows.map(([label, value]) => (
            <div
              key={label}
              className="grid gap-1 px-[22px] py-[18px] sm:grid-cols-[110px_1fr] sm:gap-4"
            >
              <dt className="font-semibold">{label}</dt>
              <dd className="m-0 text-muted-foreground">{value}</dd>
            </div>
          ))}
        </dl>
      </div>
    </section>
  )
}

function Faq() {
  return (
    <section id="faq" className="border-y border-border bg-muted py-[72px] sm:py-24">
      <div className="mx-auto w-[min(760px,100%-40px)]">
        <SectionTitle title="Questions" />
        <div className="mt-10 border-t border-border">
          {faq.map((item) => (
            <details key={item.q} className="group border-b border-border">
              <summary className="flex cursor-pointer list-none justify-between gap-4 px-1 py-5 text-[17px] font-semibold [&::-webkit-details-marker]:hidden">
                {item.q}
                <span
                  className="text-[22px] leading-none text-primary transition-transform duration-200 group-open:rotate-45"
                  aria-hidden="true"
                >
                  +
                </span>
              </summary>
              <p className="px-1 pb-[22px] text-muted-foreground">{item.a}</p>
            </details>
          ))}
        </div>
      </div>
    </section>
  )
}

function FinalCta({ release }: { release: Release | null }) {
  return (
    <section className="py-[110px] text-center">
      <div className={wrap}>
        <img
          src={logo}
          alt=""
          width={72}
          height={72}
          className="mx-auto mb-6 size-14 rounded-[14px] sm:size-[72px] sm:rounded-[18px] shadow-[0_20px_60px_-15px_rgb(85_82_230/0.55)]"
        />
        <h2 className="mb-8 text-[clamp(30px,4vw,42px)] font-bold leading-tight">
          Make your next tutorial look sharp
        </h2>
        <DownloadButton release={release}>Download for Windows</DownloadButton>
        <p className="mt-3.5 text-[13px] text-muted-foreground">
          {release ? `Version ${release.version}` : 'Latest version'} ·{' '}
          <a
            href={release?.notesUrl ?? RELEASES_URL}
            target="_blank"
            rel="noopener"
            className="text-foreground underline"
          >
            Release notes
          </a>
        </p>
      </div>
    </section>
  )
}

function Footer() {
  return (
    <footer className="border-t border-border py-6 text-[13px] text-muted-foreground">
      <div className={cn(wrap, 'flex flex-wrap items-center gap-[18px]')}>
        <span className="inline-flex items-center gap-2 text-sm font-semibold text-foreground">
          <img src={logo} alt="" width={20} height={20} className="rounded-[5px]" />
          Castwell
        </span>
        <span>Record, edit and export screen tutorials.</span>
        <a
          href={REPO_URL}
          target="_blank"
          rel="noopener"
          className="no-underline hover:text-foreground sm:ml-auto"
        >
          GitHub
        </a>
      </div>
    </footer>
  )
}

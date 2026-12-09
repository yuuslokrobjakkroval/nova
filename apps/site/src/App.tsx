import { Accordion, Card, Link } from '@heroui/react'
import { useMemo, type ReactNode } from 'react'
import { Demo } from 'src/components/Demo'
import { GitHubLogo, WindowsLogo } from 'src/components/icons'
import {
  ButtonLink,
  CopyButton,
  DownloadButton,
  PlatformChip,
  SectionTitle,
} from 'src/components/ui'
import { faq, features, outputs, steps } from 'src/content'
import { isWindows, RELEASES_URL, REPO_URL, useLatestRelease, type Release } from 'src/lib/release'
import { cn } from 'src/lib/utils'

const logo = `${import.meta.env.BASE_URL}logo.png`
const wrap = 'mx-auto w-[min(1120px,100%-40px)]'
/** HeroUI cards are borderless by default; ours carry the page's one border colour. */
const card = 'rounded-[14px] border border-border'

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
function Nav({ release }: { release: Release | null }) {
  return (
    <header className="sticky top-0 z-10 border-b border-border bg-background/70 backdrop-blur-md backdrop-saturate-150">
      <div className={cn(wrap, 'flex h-[60px] items-center gap-7')}>
        <a
          href="#top"
          className="inline-flex items-center gap-2.5 text-[17px] font-semibold no-underline"
        >
          <img src={logo} alt="" width={28} height={28} className="rounded-[7px]" />
          NovaScreen
        </a>
        <nav className="ml-auto hidden gap-6 text-sm md:flex">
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
    <section className="hero-glow relative overflow-hidden pt-[60px] pb-[72px] text-center sm:pt-[88px]">
      <div className={wrap}>
        <h1 className="text-[clamp(40px,6.4vw,72px)] leading-[1.08] font-bold tracking-[-0.035em]">
          Screen recordings,
          <br />
          <span className="text-grad">ready for every feed.</span>
        </h1>
        <p className="mx-auto mt-5 max-w-[620px] text-[clamp(17px,2vw,19px)] text-muted">
          Record a tutorial once. NovaScreen zooms in where you click, cleans up your voice, adds
          captions, and exports sharp videos for TikTok, YouTube and Discord on your own PC.
        </p>
        <div className="mt-8 flex flex-wrap justify-center gap-3">
          <DownloadButton release={release}>
            <WindowsLogo /> Download for Windows
          </DownloadButton>
          <ButtonLink href={REPO_URL} variant="outline" external>
            <GitHubLogo /> View on GitHub
          </ButtonLink>
        </div>
        <p className="mt-3.5 text-[13px] text-muted">
          Free · Windows 10 and 11 · 64-bit
          {release &&
            ` · Version ${release.version} · ${release.sizeMb} MB · Released ${release.date}`}
        </p>
        {notWindows && (
          <p className="mt-2 text-[13px] text-warning">
            NovaScreen runs on Windows. Open this page on your PC to install it.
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
          <Card key={o.platform} variant="secondary" className={cn(card, 'items-start p-[22px]')}>
            <PlatformChip platform={o.platform} />
            <Card.Description className="text-[15px] leading-6">
              <b className="font-semibold text-foreground">{o.lead}</b>
              {o.text}
            </Card.Description>
          </Card>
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
          sub="NovaScreen knows where your cursor was and when you clicked, so most of the editing happens before you open the editor."
        />
        <div className="mt-[52px] grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
          {features.map((f) => (
            <Card
              key={f.title}
              render={(props) => <article {...props} />}
              className={cn(
                card,
                'gap-2 p-[26px] transition duration-200 hover:-translate-y-0.5 hover:border-foreground/20',
              )}
            >
              <div className="mb-2.5 text-accent [&_svg]:size-6 sm:[&_svg]:size-8">{f.icon}</div>
              <Card.Header>
                <Card.Title className="text-lg leading-7 font-semibold">{f.title}</Card.Title>
                <Card.Description className="text-[15px] leading-6">{f.text}</Card.Description>
              </Card.Header>
            </Card>
          ))}
        </div>
      </div>
    </section>
  )
}

function HowItWorks() {
  return (
    <section id="how" className="border-y border-border bg-background-secondary py-[72px] sm:py-24">
      <div className={wrap}>
        <SectionTitle title="Three steps, one recording" />
        <ol className="mt-[52px] grid list-none gap-4 p-0 md:grid-cols-3">
          {steps.map((s, i) => (
            <li key={s.title}>
              <Card className={cn(card, 'h-full gap-2 p-7')}>
                <span className="bg-grad mb-2.5 grid size-[34px] place-items-center rounded-full text-[15px] font-bold text-white">
                  {i + 1}
                </span>
                <Card.Header>
                  <Card.Title className="text-xl leading-7 font-semibold">{s.title}</Card.Title>
                  <Card.Description className="text-[15px] leading-6">{s.text}</Card.Description>
                </Card.Header>
              </Card>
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
    ['Graphics', 'An NVIDIA GPU makes exports much faster. Without one, NovaScreen uses the CPU.'],
    ['Captions', 'Optional. The System page shows what is set up and what is missing.'],
  ]
  return (
    <section id="requirements" className="py-[72px] sm:py-24">
      <div className={cn(wrap, 'grid items-start gap-8 lg:grid-cols-[1fr_1.2fr] lg:gap-14')}>
        <div>
          <h2 className="text-[clamp(30px,4vw,42px)] leading-tight font-bold">What you need</h2>
          <p className="mt-3.5 max-w-[620px] text-[17px] text-muted">
            NovaScreen installs in a few seconds and updates itself when a new version is out. Your
            recordings and settings are kept.
          </p>
        </div>
        <Card className={cn(card, 'gap-0 p-0')}>
          <dl className="m-0 divide-y divide-border">
            {rows.map(([label, value]) => (
              <div
                key={label}
                className="grid gap-1 px-[22px] py-[18px] sm:grid-cols-[110px_1fr] sm:gap-4"
              >
                <dt className="font-semibold">{label}</dt>
                <dd className="m-0 text-muted">{value}</dd>
              </div>
            ))}
          </dl>
        </Card>
      </div>
    </section>
  )
}

function Faq() {
  return (
    <section id="faq" className="border-y border-border bg-background-secondary py-[72px] sm:py-24">
      <div className="mx-auto w-[min(760px,100%-40px)]">
        <SectionTitle title="Questions" />
        <Accordion className="mt-10">
          {faq.map((item) => (
            <Accordion.Item key={item.q} id={item.q}>
              <Accordion.Heading>
                <Accordion.Trigger className="py-5 text-left text-[17px] font-semibold">
                  {item.q}
                  <Accordion.Indicator className="text-accent" />
                </Accordion.Trigger>
              </Accordion.Heading>
              <Accordion.Panel>
                <Accordion.Body className="pb-5 text-base text-muted">{item.a}</Accordion.Body>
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
    <section className="py-[110px] text-center">
      <div className={wrap}>
        <img
          src={logo}
          alt=""
          width={72}
          height={72}
          className="mx-auto mb-6 size-14 rounded-[14px] shadow-[0_20px_60px_-15px_rgb(85_82_230/0.55)] sm:size-[72px] sm:rounded-[18px]"
        />
        <h2 className="mb-8 text-[clamp(30px,4vw,42px)] leading-tight font-bold">
          Make your next tutorial look sharp
        </h2>
        <DownloadButton release={release}>Download for Windows</DownloadButton>
        <p className="mt-3.5 text-[13px] text-muted">
          {release ? `Version ${release.version}` : 'Latest version'} ·{' '}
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
    <footer className="border-t border-border py-6 text-[13px] text-muted">
      <div className={cn(wrap, 'flex flex-wrap items-center gap-[18px]')}>
        <span className="inline-flex items-center gap-2 text-sm font-semibold text-foreground">
          <img src={logo} alt="" width={20} height={20} className="rounded-[5px]" />
          NovaScreen
        </span>
        <span>Record, edit and export screen tutorials.</span>
        <Link
          href={REPO_URL}
          target="_blank"
          rel="noopener"
          className="text-[13px] text-muted no-underline hover:text-foreground sm:ml-auto"
        >
          GitHub
        </Link>
      </div>
    </footer>
  )
}

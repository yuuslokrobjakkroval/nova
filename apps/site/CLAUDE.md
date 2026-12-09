# CLAUDE.md

Guidance for Claude Code when working in `apps/site/`.

## Project

The download page for **NovaScreen**, the Windows desktop app in this repo (`apps/desktop`; the code still
uses the old name `scaler`). One static page: hero with an animated demo, platform outputs, features, how it
works, requirements, FAQ, final call to action. No routing, no backend, no accounts.

Stack: Vite + React 19 + TypeScript + Tailwind CSS 4 (via `@tailwindcss/vite`) + **HeroUI v3** (`@heroui/react`,
`@heroui/styles`; built on React Aria, no Provider needed). Fonts are Geist and Geist Mono from
`@fontsource-variable/*` (no Google Fonts request).

HeroUI: use its components for UI parts (`Button`, `Card`, `Chip`, `Accordion`, `Link`, …) with the compound API
(`<Card.Title>`, `<Accordion.Item>`). Check the installed types under `node_modules/@heroui/react/dist/components/`
rather than guessing props. `Navbar` and `Snippet`/`CodeBlock` are HeroUI **Pro** (paid): the header and the copy
button are our own markup. Anything that must be a real link (the download buttons) is an `<a>` styled with
`buttonVariants(...)`, not a `<Button>`, so it downloads and works without JavaScript.

## Commands

```bash
npm install            # once
npm run dev            # http://localhost:5180 with hot reload
npm run build          # tsc -b && vite build -> dist/
npm run preview        # serve dist/
npm run format         # prettier --write
npm run format:check
```

Run `npm run build` and `npm run format:check` before calling a change done.

Formatting (`.prettierrc.json`): 2-space indent, **no semicolons**, single quotes, trailing commas, 100-character
line width.

## Layout of the code

- `src/App.tsx`: the page, one function per section (`Nav`, `Hero`, `Outputs`, `Features`, `HowItWorks`,
  `Requirements`, `Faq`, `FinalCta`, `Footer`). The look follows the film hero: a compact nav bar floating
  over it, left-aligned numbered section headings, and content separated by hairline `border-border` rules
  rather than boxed in cards.
- `src/content.tsx`: all the copy for features, outputs, steps and FAQ. Edit text here, not in `App.tsx`.
- `src/components/ui.tsx`: `ButtonLink` (anchor styled with HeroUI `buttonVariants`), `DownloadButton`,
  `PlatformChip` (HeroUI `Chip`), `CopyButton` (HeroUI `Button`), `SectionHeader` (numbered label, large
  left-aligned title, optional context line; `stacked` when it sits in its own column).
- `src/components/icons.tsx`: the line icons (24×24, stroke 1.8, round joins) and the Windows/GitHub logos.
- `src/components/FilmHero.tsx`: the hero: headline, copy and buttons, then a wide stage playing a muted film loop
  with a sound button and a loop line (adapted from the shadcncraft `hero-48` block, rebuilt with HeroUI and our
  tokens rather than installed with the shadcn CLI). The film is `public/hero.mp4` with an optional
  `public/hero.jpg` poster; until it exists (or if it fails to load) the stage plays the `Demo` animation, with
  the loop line on the demo's 9 s clock. Keep the film on this
  origin (the CSP allows only `'self'` for media).
- `src/components/Demo.tsx` + `demo.css`: the hero animation (the film's stand-in). A mock editor (`Screen`) is rendered three times:
  the 16:9 recording, and inside the phone a blurred background copy and a zooming "camera" copy. All three
  mount together, so their 9 s CSS animations stay in step. The mock is sized in container query units (`cqw`) so
  each copy scales with its frame. The camera keyframes (`@keyframes cam`) are computed from the click points
  (`.ring.r1`, `.ring.r2`, and the cursor keyframes); move a click point and recompute them together. This file is
  plain CSS on purpose: it is an illustration, not layout.
- `src/lib/release.ts`: `useLatestRelease()` asks the GitHub API for the latest release of
  `yuuslokrobjakkroval/nova` and returns the `*_x64-setup.exe` asset's direct link, version, size and date.
  Until it answers (or if it fails) the download buttons link to `.../releases/latest`, so they always work.
  The installer name comes from `scripts/release.ps1` (`NovaScreen_<version>_x64-setup.exe`); if that naming
  changes, update the regex here.
- `src/lib/utils.ts`: `cn()` (clsx + tailwind-merge). Combine class names with it, not template strings.
- `public/`: `logo.png` (copy of `apps/desktop/frontend/public/logo.png`) and `favicon.png`.

Imports use the `src/` alias (`import { cn } from 'src/lib/utils'`), set in `tsconfig*.json` and `vite.config.ts`.
`vite.config.ts` uses `base: './'` so the build works under `/scaler/` on GitHub Pages and at `/` on a custom domain;
reference public files through `import.meta.env.BASE_URL`, never with a leading `/`.

## Styling rules

Colours are HeroUI theme variables, set to NovaScreen's palette in `src/index.css` (`:root`, unlayered so they beat
HeroUI's layered defaults; `index.html` sets `class="dark" data-theme="dark"`). Use HeroUI's class names:
`bg-background`, `bg-background-secondary` (alternate sections), `text-foreground`, `bg-surface` (cards),
`text-muted` (secondary text: in HeroUI `muted` is a text colour), `text-accent` / `bg-accent` (brand teal),
`text-accent-foreground`, `border-border`. Platform colours `tiktok`, `youtube`, `discord` are in `@theme`. No hex
values outside `index.css` and `demo.css`. The brand gradient (logo teal to indigo) is the `text-grad` / `bg-grad`
utilities. To change a colour, change the variable in `index.css`, not the components.

1. **Icons have no border and no background.** No tinted tile, circle or `bg-*` box behind an icon, and no
   `border`, `ring`, `outline` or inset shadow around one. An icon is just the icon in `text-accent` (or
   `text-muted` for secondary ones).
2. **Icons scale with the screen.** Decorative icons use responsive sizes (feature icons
   `[&_svg]:size-6 sm:[&_svg]:size-8`). Icons inside buttons keep their fixed size (`size-[18px]`). The logo image
   is sized to the text beside it (28 px in the nav, 20 px in the footer).
3. **Borders use `border-border`.** HeroUI cards are borderless with a shadow by default; ours are flat
   (`--surface-shadow: none`) and get `border border-border`. Every card, divider, button outline and frame uses `border-border` (or
   `var(--color-border)` in `demo.css`) at rest: no opacity variants, no coloured borders. A hover or focus state may
   change the border colour (`hover:border-foreground/20`).
4. **Badges have no border.** Platform chips are a HeroUI `Chip` with a tinted background and coloured text
   (`PlatformChip`).
5. Keep the page dark-only; it matches the app's dark theme.

## Copy

Write the way the README does: short sentences, concrete facts, no hype words. Every claim on the page must be
true of the current app. Check `README.md` at the repo root (it describes each feature) before adding or changing
one. Things that are true today and easy to get wrong:

- Windows 10/11 x64 only (NSIS installer). No Mac, Linux or mobile app yet.
- FFmpeg is required and not bundled (`winget install Gyan.FFmpeg`).
- Captions are English only and need whisper.cpp set up; the app's System page shows what is missing.
- The repo has no licence, so do not call the app open source.
- The installer is not code-signed, so Windows SmartScreen warns on first run (the FAQ explains it).

## Deployment

Deployed with **Dokploy** as a Docker image:

- `Dockerfile`: stage 1 (`node:22-alpine`) runs `npm ci` and `npm run build`; stage 2 (`nginx:1.27-alpine`) serves
  `dist/` on port 80 with a `/healthz` healthcheck. The build context is the **repo root**, so its paths start
  with `apps/site/`; `Dockerfile.dockerignore` (BuildKit reads it in place of a root `.dockerignore`) sends only
  `apps/site` minus `node_modules`, `dist` and `.claude`. Local build, from the repo root:
  `docker build -f apps/site/Dockerfile .`
- `nginx.conf`: gzip; `assets/*` cached for a year (Vite hashes their names), everything else `no-cache` so a deploy
  shows at once; security headers including a Content-Security-Policy. Its `style-src` allows one hash: the fixed `<style>` React Aria injects for pressable
  elements; after a HeroUI/react-aria update, check the browser console for a CSP error naming a new hash.
  **If the page starts loading anything from
  another origin (analytics, a video host, an API), add that origin to the CSP** in both places it appears, or the
  browser blocks it. nginx's `add_header` in a `location` replaces the server-level headers, which is why they are
  repeated there.
- Dokploy application settings: Build Path `/`, Build Type `Dockerfile`, Docker File `apps/site/Dockerfile`,
  Docker Context Path `.`, Trigger Type On Push, Watch Paths `apps/site/**` (so app-only commits don't redeploy the site), domain on container
  port 80 with HTTPS (Traefik terminates TLS; nginx only speaks HTTP).

`dist/` is git-ignored.

## Safety rules

- Never commit or push unless asked. Never force-push.
- Do not touch `apps/desktop`, the crates or `scripts/release.ps1` from site work.
- Never put tokens or secrets in the site; it is public and fully client-side.

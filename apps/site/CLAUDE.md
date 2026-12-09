# CLAUDE.md

Guidance for Claude Code when working in `apps/site/`.

## Project

The download page for **Castwell**, the Windows desktop app in this repo (`apps/desktop`; the code still
uses the old name `scaler`). One static page: hero with an animated demo, platform outputs, features, how it
works, requirements, FAQ, final call to action. No routing, no backend, no accounts.

Stack: Vite + React 19 + TypeScript + Tailwind CSS 4 (via `@tailwindcss/vite`), the same as the desktop UI in
`apps/desktop/frontend`. Fonts are Geist and Geist Mono from `@fontsource-variable/*` (no Google Fonts request).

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
  `Requirements`, `Faq`, `FinalCta`, `Footer`).
- `src/content.tsx`: all the copy for features, outputs, steps and FAQ. Edit text here, not in `App.tsx`.
- `src/components/ui.tsx`: `ButtonLink`, `DownloadButton`, `Chip` (platform label), `CopyButton`, `SectionTitle`.
- `src/components/icons.tsx`: the line icons (24×24, stroke 1.8, round joins) and the Windows/GitHub logos.
- `src/components/Demo.tsx` + `demo.css`: the hero animation. A mock editor (`Screen`) is rendered three times:
  the 16:9 recording, and inside the phone a blurred background copy and a zooming "camera" copy. All three
  mount together, so their 9 s CSS animations stay in step. The mock is sized in container query units (`cqw`) so
  each copy scales with its frame. The camera keyframes (`@keyframes cam`) are computed from the click points
  (`.ring.r1`, `.ring.r2`, and the cursor keyframes); move a click point and recompute them together. This file is
  plain CSS on purpose: it is an illustration, not layout.
- `src/lib/release.ts`: `useLatestRelease()` asks the GitHub API for the latest release of
  `yuuslokrobjakkroval/scaler` and returns the `*_x64-setup.exe` asset's direct link, version, size and date.
  Until it answers (or if it fails) the download buttons link to `.../releases/latest`, so they always work.
  The installer name comes from `scripts/release.ps1` (`Castwell_<version>_x64-setup.exe`); if that naming
  changes, update the regex here.
- `src/lib/utils.ts`: `cn()` (clsx + tailwind-merge). Combine class names with it, not template strings.
- `public/`: `logo.png` (copy of `apps/desktop/frontend/public/logo.png`) and `favicon.png`.

Imports use the `src/` alias (`import { cn } from 'src/lib/utils'`), set in `tsconfig*.json` and `vite.config.ts`.
`vite.config.ts` uses `base: './'` so the build works under `/scaler/` on GitHub Pages and at `/` on a custom domain;
reference public files through `import.meta.env.BASE_URL`, never with a leading `/`.

## Styling rules

Theme tokens are in `src/index.css` under `@theme`, with shadcn-style names: `background`, `foreground`, `card`,
`muted` (alternate section background), `muted-foreground`, `primary` (teal), `primary-hover`,
`primary-foreground`, `border`, and the platform colours `tiktok`, `youtube`, `discord`. Use the token classes
(`text-primary`, `bg-card`, `border-border`), not hex values, outside `demo.css`. The brand gradient (logo teal to
indigo) is the `text-grad` / `bg-grad` utilities.

1. **Icons have no border and no background.** No tinted tile, circle or `bg-*` box behind an icon, and no
   `border`, `ring`, `outline` or inset shadow around one. An icon is just the icon in `text-primary` (or
   `text-muted-foreground` for secondary ones).
2. **Icons scale with the screen.** Decorative icons use responsive sizes (feature icons
   `[&_svg]:size-6 sm:[&_svg]:size-8`). Icons inside buttons keep their fixed size (`size-[18px]`). The logo image
   is sized to the text beside it (28 px in the nav, 20 px in the footer).
3. **Borders use `border-border`.** Every card, divider, button outline and frame uses `border-border` (or
   `var(--color-border)` in `demo.css`) at rest: no opacity variants, no coloured borders. A hover or focus state may
   change the border colour (`hover:border-foreground/20`).
4. **Badges have no border.** Platform chips are a tinted background with coloured text (`Chip`).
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
  `dist/` on port 80 with a `/healthz` healthcheck. The build context is this folder (`.dockerignore` keeps
  `node_modules`, `dist` and `.claude` out).
- `nginx.conf`: gzip; `assets/*` cached for a year (Vite hashes their names), everything else `no-cache` so a deploy
  shows at once; security headers including a Content-Security-Policy. **If the page starts loading anything from
  another origin (analytics, a video host, an API), add that origin to the CSP** in both places it appears, or the
  browser blocks it. nginx's `add_header` in a `location` replaces the server-level headers, which is why they are
  repeated there.
- Dokploy application settings: Build Type `Dockerfile`, Dockerfile Path `apps/site/Dockerfile`, Docker Context
  Path `apps/site`, Watch Paths `apps/site/**` (so app-only commits don't redeploy the site), domain on container
  port 80 with HTTPS (Traefik terminates TLS; nginx only speaks HTTP).

`dist/` is git-ignored.

## Safety rules

- Never commit or push unless asked. Never force-push.
- Do not touch `apps/desktop`, the crates or `scripts/release.ps1` from site work.
- Never put tokens or secrets in the site; it is public and fully client-side.

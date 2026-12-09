import type { ReactNode, SVGProps } from 'react'

/** Line icons in the style of the app (1.8 stroke, round joins). */
function Line({ children, ...props }: SVGProps<SVGSVGElement> & { children: ReactNode }) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.8"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      {...props}
    >
      {children}
    </svg>
  )
}

export const icons = {
  zoom: (
    <Line>
      <circle cx="11" cy="11" r="6.5" />
      <path d="m20 20-4.4-4.4M11 8.5v5M8.5 11h5" />
    </Line>
  ),
  cursor: (
    <Line>
      <path d="M5 3v15l4-3.8 2.6 5.8 2.7-1.2-2.6-5.7H17z" />
    </Line>
  ),
  mic: (
    <Line>
      <rect x="9" y="3" width="6" height="11" rx="3" />
      <path d="M5.5 11a6.5 6.5 0 0 0 13 0M12 17.5V21" />
    </Line>
  ),
  captions: (
    <Line>
      <rect x="3" y="5" width="18" height="14" rx="2.5" />
      <path d="M7 13h4M13 13h4M7 16h7" />
    </Line>
  ),
  wave: (
    <Line>
      <path d="M4 12h3l2-5 3 10 2-5h6" />
    </Line>
  ),
  chapters: (
    <Line>
      <path d="M4 6h16M4 12h10M4 18h13" />
      <circle cx="19" cy="12" r="1.5" />
    </Line>
  ),
  timeline: (
    <Line>
      <rect x="3" y="4" width="18" height="12" rx="2" />
      <path d="M3 20h18M7 20v-4M12 20v-2M17 20v-4" />
    </Line>
  ),
  bolt: (
    <Line>
      <path d="M13 2 4 14h7l-1 8 9-12h-7z" />
    </Line>
  ),
  soundOff: (
    <Line>
      <path d="M4 9.5h3.5L12 5.5v13l-4.5-4H4z" />
      <path d="m16 9.5 5 5M21 9.5l-5 5" />
    </Line>
  ),
  lock: (
    <Line>
      <rect x="5" y="10" width="14" height="10" rx="2" />
      <path d="M8 10V7a4 4 0 0 1 8 0v3" />
    </Line>
  ),
}

export function WindowsLogo() {
  return (
    <svg className="size-[18px] flex-none" viewBox="0 0 24 24" aria-hidden="true">
      <path
        d="M3 5.5 10.5 4.4v7.1H3zM11.5 4.3 21 3v8.5h-9.5zM3 12.5h7.5v7.1L3 18.5zM11.5 12.5H21V21l-9.5-1.3z"
        fill="currentColor"
      />
    </svg>
  )
}

export function GitHubLogo() {
  return (
    <svg className="size-[18px] flex-none" viewBox="0 0 24 24" aria-hidden="true">
      <path
        fill="currentColor"
        d="M12 2a10 10 0 0 0-3.16 19.49c.5.09.68-.22.68-.48v-1.7c-2.78.6-3.37-1.34-3.37-1.34-.45-1.16-1.11-1.47-1.11-1.47-.91-.62.07-.61.07-.61 1 .07 1.53 1.03 1.53 1.03.9 1.52 2.34 1.08 2.91.83.09-.65.35-1.09.63-1.34-2.22-.25-4.55-1.11-4.55-4.94 0-1.09.39-1.98 1.03-2.68-.1-.25-.45-1.27.1-2.64 0 0 .84-.27 2.75 1.02a9.6 9.6 0 0 1 5 0c1.91-1.29 2.75-1.02 2.75-1.02.55 1.37.2 2.39.1 2.64.64.7 1.03 1.59 1.03 2.68 0 3.84-2.34 4.69-4.57 4.93.36.31.68.92.68 1.85v2.75c0 .27.18.58.69.48A10 10 0 0 0 12 2"
      />
    </svg>
  )
}

import { useEffect, useState } from 'react'

export const REPO = 'yuuslokrobjakkroval/scaler'
export const REPO_URL = `https://github.com/${REPO}`
/** Where the download buttons go until (or unless) GitHub tells us the installer's own address. */
export const RELEASES_URL = `${REPO_URL}/releases/latest`

export type Release = {
  /** Direct link to the x64 setup .exe. */
  url: string
  version: string
  sizeMb: string
  date: string
  notesUrl: string
}

type GitHubRelease = {
  tag_name: string
  html_url: string
  published_at: string
  assets: { name: string; size: number; browser_download_url: string }[]
}

/** The newest GitHub release's installer, or null while loading or if GitHub cannot be reached. */
export function useLatestRelease(): Release | null {
  const [release, setRelease] = useState<Release | null>(null)

  useEffect(() => {
    const ctrl = new AbortController()
    fetch(`https://api.github.com/repos/${REPO}/releases/latest`, {
      headers: { Accept: 'application/vnd.github+json' },
      signal: ctrl.signal,
    })
      .then((r) => (r.ok ? (r.json() as Promise<GitHubRelease>) : Promise.reject(r.status)))
      .then((rel) => {
        const exe = rel.assets.find((a) => /_x64-setup\.exe$/i.test(a.name))
        if (!exe) return
        setRelease({
          url: exe.browser_download_url,
          version: rel.tag_name.replace(/^v/, ''),
          sizeMb: (exe.size / 1024 / 1024).toFixed(1),
          date: new Date(rel.published_at).toLocaleDateString(undefined, {
            year: 'numeric',
            month: 'short',
            day: 'numeric',
          }),
          notesUrl: rel.html_url,
        })
      })
      .catch(() => {
        /* keep the releases-page fallback */
      })
    return () => ctrl.abort()
  }, [])

  return release
}

export const isWindows = () => {
  const nav = navigator as Navigator & { userAgentData?: { platform: string } }
  return /win/i.test(nav.userAgentData?.platform || navigator.userAgent)
}

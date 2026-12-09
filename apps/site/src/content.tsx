import type { ReactNode } from 'react'
import { icons } from 'src/components/icons'

export const features: { icon: ReactNode; title: string; text: ReactNode }[] = [
  {
    icon: icons.zoom,
    title: 'Auto-zoom on clicks',
    text: 'Zooms in as you click and eases back out after a pause. Follows the cursor across the screen. Flat 2D, or a 3D lean toward the action.',
  },
  {
    icon: icons.cursor,
    title: 'A cursor that looks good',
    text: 'The recorder logs your cursor instead of filming it, then draws a smooth one in the size you pick, with ring, ripple or dot click effects.',
  },
  {
    icon: icons.mic,
    title: 'A clean voice',
    text: 'Removes speaker echo, keyboard and fan noise (AI noise suppression built in) and sets the loudness every platform expects.',
  },
  {
    icon: icons.captions,
    title: 'Captions',
    text: 'English captions made on your PC, with the spoken word highlighted on TikTok and Discord and a subtitle file for YouTube.',
  },
  {
    icon: icons.wave,
    title: 'No dead air',
    text: (
      <>
        Shortens pauses only where you are silent <em>and</em> the screen is still. Quiet typing and
        long installs stay in.
      </>
    ),
  },
  {
    icon: icons.chapters,
    title: 'Parts and chapters',
    text: 'Long videos are split into parts at a clean sentence end. YouTube chapters are drafted and titled from what you said.',
  },
  {
    icon: icons.timeline,
    title: 'An editor with a timeline',
    text: 'See the export before it exists. Drag zooms to aim them, cut parts out, trim to the playhead, and switch between 9:16 and 16:9.',
  },
  {
    icon: icons.bolt,
    title: 'Fast exports on your GPU',
    text: "Uses NVIDIA's video encoder when there is one and the CPU when there isn't. Exports run in the background and can be cancelled.",
  },
  {
    icon: icons.lock,
    title: 'Private by design',
    text: 'Everything runs on your PC. Nothing is uploaded. The cursor log notes when a key was pressed, never which one.',
  },
]

export const outputs = [
  {
    platform: 'tiktok',
    stat: '1080×1920',
    text: 'Vertical, zoomed on the action, captions burned in, long videos split into parts.',
  },
  {
    platform: 'youtube',
    stat: 'Up to 1440p',
    text: 'High enough that YouTube serves its sharper codecs. Comes with chapters and an .srt file.',
  },
  {
    platform: 'discord',
    stat: '10 MB',
    text: 'Fits the upload limit, 10 MB by default, at the best quality that still looks watchable.',
  },
] as const

export const steps = [
  {
    title: 'Record',
    text: 'Pick a screen or an area and press record. NovaScreen captures the picture, your mic and the system sound, and logs the cursor.',
  },
  {
    title: 'Edit',
    text: 'The recording opens with zooms already placed. Adjust them, cut mistakes, and choose the look: background, corners, shadow.',
  },
  {
    title: 'Export',
    text: 'Tick TikTok, YouTube and Discord. Each gets its own file, sized and encoded for that platform. Keep working while they render.',
  },
]

export const faq: { q: string; a: ReactNode }[] = [
  { q: 'Is NovaScreen free?', a: 'Yes. There is no account, no watermark and no time limit.' },
  {
    q: 'Windows says "Windows protected your PC". Is that safe?',
    a: (
      <>
        Windows shows this for new apps it has not seen many times yet. Click <b>More info</b>, then{' '}
        <b>Run anyway</b>. The installer is the one published on the project's GitHub releases page.
      </>
    ),
  },
  {
    q: 'Can I use recordings from OBS?',
    a: "Yes. Drop any recording on the window to open it in the editor. Recordings from NovaScreen's own recorder get the most out of it, because it also logs the cursor and keeps the system sound separate for echo removal.",
  },
  {
    q: 'Does it upload my videos anywhere?',
    a: 'No. Recording, editing, captions and exports all run on your PC. The only thing NovaScreen asks the internet for is whether a new version is out, and you can turn that off.',
  },
  { q: 'Is there a Mac or Linux version?', a: 'Not yet. NovaScreen is Windows only for now.' },
  {
    q: 'How do updates work?',
    a: 'NovaScreen checks for a new version when it starts and every few hours. One click installs it over the current version, and it waits until you finish recording or exporting.',
  },
]

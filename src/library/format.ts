import { filesize } from 'filesize'
import { basename } from 'pathe'

import type { Source } from './api'

/** A drive's name, or the last part of a folder's path. */
export const sourceName = ({ label, path }: Pick<Source, 'label' | 'path'>) =>
  label || basename(path) || path

/** A folder's own name, or "Library on nas" for a share. */
export function destinationName(path: string) {
  const parts = path.split(/[\\/]+/).filter(Boolean)
  if (path.startsWith('\\\\') && parts.length === 2) return `${parts[1]} on ${parts[0]}`
  return parts.at(-1) ?? path
}

const ordinal = new Intl.PluralRules('en-US', { type: 'ordinal' })
const SUFFIXES: Partial<Record<Intl.LDMLPluralRule, string>> = {
  one: 'st',
  two: 'nd',
  few: 'rd',
}

/** "1st", "2nd" and so on. */
export const formatRank = (place: number) => `${place}${SUFFIXES[ordinal.select(place)] ?? 'th'}`

const count = new Intl.NumberFormat('en-US')

export const formatCount = (value: number) => count.format(value)

/** "1 group", "2 groups". */
export const formatAmount = (value: number, one: string, many = `${one}s`) =>
  `${count.format(value)} ${value === 1 ? one : many}`

/** Uses 1024-based units, as Windows does. */
export function formatBytes(bytes: number) {
  // One decimal below ten, as in "1.5 KB", and none above.
  const round = (value: number) => (value < 10 ? 1 : 0)
  const parts = filesize(bytes, { standard: 'jedec', output: 'object' })
  return filesize(bytes, {
    standard: 'jedec',
    round: round(Number(parts.value)),
    pad: parts.exponent > 0,
  })
}

const clock = new Intl.DurationFormat('en-US', { style: 'digital', hoursDisplay: 'auto' })

/** As on a video player: "0:42" or "1:02:03". */
export function formatDuration(milliseconds: number) {
  const total = Math.round(milliseconds / 1000)
  const text = clock.format({
    hours: Math.floor(total / 3600),
    minutes: Math.floor(total / 60) % 60,
    seconds: total % 60,
  })
  return text.startsWith('0') ? text.slice(1) : text
}

const date = new Intl.DateTimeFormat('en-US', { dateStyle: 'medium', timeStyle: 'short' })

export const formatDate = (milliseconds: number) => date.format(milliseconds)

/** The shorter side, as in "2160p". */
export const resolutionLabel = (width: number, height: number) => `${Math.min(width, height)}p`

const RATIOS: [number, number][] = [
  [1, 1],
  [5, 4],
  [4, 3],
  [3, 2],
  [16, 10],
  [16, 9],
  [21, 9],
]

/** The nearest common ratio, or a decimal such as "2.39:1". */
export function ratioLabel(width: number, height: number) {
  const long = Math.max(width, height)
  const short = Math.min(width, height)
  const portrait = height > width
  for (const [a, b] of RATIOS) {
    if (Math.abs(long / short - a / b) / (a / b) < 0.01) {
      return portrait ? `${b}:${a}` : `${a}:${b}`
    }
  }
  const value = (long / short).toFixed(2)
  return portrait ? `1:${value}` : `${value}:1`
}
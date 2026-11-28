import type { Reads, ScanTimes } from './api'
import { formatCount } from './format'

/** "850 ms", "12.4 s" or "3 min 05 s". */
export function formatTime(milliseconds: number) {
  if (milliseconds < 1000) return `${Math.round(milliseconds)} ms`
  if (milliseconds < 60_000) return `${(milliseconds / 1000).toFixed(1)} s`
  const seconds = Math.round(milliseconds / 1000)
  return `${Math.floor(seconds / 60)} min ${String(seconds % 60).padStart(2, '0')} s`
}

function reads(name: string, { count, time }: Reads) {
  return count ? `  ${name}: ${formatCount(count)}, ${formatTime(time / count)} each` : null
}

/** A scan's times as plain text, ready to copy. */
export function describeScan(path: string, found: number, times: ScanTimes) {
  const named = times.listing + times.details + times.database + times.grouping
  return [
    `${path}`,
    `Total ${formatTime(times.total)} · ${formatCount(found)} media files · ${formatCount(times.folders)} folders`,
    `Listing folders: ${formatTime(times.listing)}`,
    `Reading file details: ${formatTime(times.details)}`,
    reads('Photos', times.photos),
    reads('Videos', times.videos),
    reads('Sounds', times.sounds),
    reads('Stream files', times.streamFiles),
    `Library database: ${formatTime(times.database)}`,
    `Grouping streams: ${formatTime(times.grouping)}`,
    `Other: ${formatTime(Math.max(0, times.total - named))}`,
  ]
    .filter(Boolean)
    .join('\n')
}
import type { ConnectionKind, ConnectionTest, Source } from './api'
import { timeLeft } from './eta'
import { formatBytes } from './format'
import type { IconName } from '@/components/icons'

export const KINDS: Record<ConnectionKind, { name: string; icon: IconName }> = {
  folder: { name: 'Local folder', icon: 'folder' },
  usb: { name: 'USB drive', icon: 'disk' },
  network: { name: 'Network share', icon: 'server' },
}

export type State = 'online' | 'sign-in' | 'offline'

export function stateOf(source: Source): State {
  if (source.online) return 'online'
  return source.signIn ? 'sign-in' : 'offline'
}

export function formatLatency(milliseconds: number) {
  return `${milliseconds < 10 ? milliseconds.toFixed(1) : Math.round(milliseconds)} ms`
}

export function formatSpeed(test: ConnectionTest | null | undefined) {
  if (!test) return 'Not tested'
  return test.bytesPerSecond === null ? 'No file to read' : `${formatBytes(test.bytesPerSecond)}/s`
}

const time = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit' })
const day = new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'short' })

/** "Just now", "Today, 14:05" or "12 Nov, 09:30". */
export function formatWhen(milliseconds: number, now: number) {
  if (now - milliseconds < 60_000) return 'Just now'
  const today = new Date(milliseconds).toDateString() === new Date(now).toDateString()
  return `${today ? 'Today' : day.format(milliseconds)}, ${time.format(milliseconds)}`
}

/** For work that takes seconds. */
export function shortTimeLeft(seconds: number) {
  return seconds < 60 ? `about ${Math.max(1, Math.ceil(seconds))} s left` : timeLeft(seconds)
}

/** Seconds left, from how long the finished part took. Null while too early. */
export function estimate(fraction: number, elapsed: number) {
  return fraction > 0 && elapsed >= 300 ? ((elapsed / fraction) * (1 - fraction)) / 1000 : null
}
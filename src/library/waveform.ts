/** Waveforms, drawn by wavesurfer.js over a sound that is already playing. */
import WaveSurfer from 'wavesurfer.js'

import type { Media } from './api'
import { thumbnailKey } from './thumbnailQueue'

/** The most the app sends in one reply, which a waveform needs. */
const MOST_BYTES = 256 * 1024 * 1024
/** A longer sound would take too much memory once decoded. */
const MOST_MILLISECONDS = 60 * 60 * 1000

/** Peaks already read, so going back to a sound reads nothing. */
const known = new Map<string, { peaks: number[][]; duration: number }>()

export function hasWaveform(media: Media) {
  return (
    known.has(thumbnailKey(media)) ||
    (media.size <= MOST_BYTES && (media.duration ?? 0) <= MOST_MILLISECONDS)
  )
}

export interface Waveform {
  destroy: () => void
}

export function createWaveform(
  container: HTMLElement,
  audio: HTMLAudioElement,
  url: string,
  media: Media,
  on: { reading: (percent: number) => void; drawn: () => void; failed: () => void },
): Waveform {
  const key = thumbnailKey(media)
  const before = known.get(key)
  const color = (name: string) =>
    getComputedStyle(document.documentElement).getPropertyValue(`--color-${name}`)
  const wave = WaveSurfer.create({
    container,
    media: audio,
    // The same address as the sound's own, so playing is not interrupted.
    url,
    peaks: before?.peaks,
    duration: before?.duration,
    height: 'auto',
    waveColor: color('muted'),
    progressColor: color('accent'),
    cursorWidth: 0,
    barWidth: 3,
    barGap: 3,
    barRadius: 2,
    normalize: true,
    dragToSeek: true,
  })
  let drawn = false
  wave.on('loading', on.reading)
  wave.on('ready', () => {
    drawn = true
    if (!before) {
      known.set(key, {
        peaks: wave.exportPeaks({ channels: 1, maxLength: 2000 }),
        duration: wave.getDuration(),
      })
    }
    on.drawn()
  })
  // The sound's own failures are reported here too.
  wave.on('error', () => !drawn && on.failed())
  return { destroy: () => wave.destroy() }
}
import { describe, expect, it } from 'vite-plus/test'

import { formatBytes, formatDuration, ratioLabel, resolutionLabel, sourceName } from '../format'
import { CAPTION, GAP, aspect, layout, visible } from '../masonry'
import { createThumbnailQueue } from '../thumbnailQueue'
import { totals } from '../totals'
import {
  audioNames,
  bestRendition,
  bridgeDashAudio,
  engineFor,
  playbackError,
  startAtBestQuality,
  type DashMedia,
  type RenditionList,
} from '../player'

const photo = { kind: 'photo' as const, width: 4000, height: 3000 }
const settle = () => new Promise((resolve) => setTimeout(resolve))

describe('format', () => {
  it('formats sizes in 1024-based units', () => {
    expect(formatBytes(0)).toBe('0 B')
    expect(formatBytes(1536)).toBe('1.5 KB')
    expect(formatBytes(28 * 1024 * 1024)).toBe('28 MB')
  })

  it('names a source by its drive or its last folder', () => {
    expect(sourceName({ label: 'CARD (F:)', path: 'F:\\' })).toBe('CARD (F:)')
    expect(sourceName({ label: '', path: 'D:\\Footage' })).toBe('Footage')
    expect(sourceName({ label: '', path: '\\\\nas\\photos' })).toBe('photos')
    expect(sourceName({ label: '', path: 'F:\\' })).toBe('F:')
  })

  it('formats video lengths', () => {
    expect(formatDuration(7_000)).toBe('0:07')
    expect(formatDuration(151_400)).toBe('2:31')
    expect(formatDuration(600_000)).toBe('10:00')
    expect(formatDuration(3_723_000)).toBe('1:02:03')
  })

  it('labels resolution and ratio in either orientation', () => {
    expect(resolutionLabel(2160, 3840)).toBe('2160p')
    expect(ratioLabel(6000, 4000)).toBe('3:2')
    expect(ratioLabel(1080, 1920)).toBe('9:16')
    expect(ratioLabel(1366, 768)).toBe('16:9')
    expect(ratioLabel(2390, 1000)).toBe('2.39:1')
  })
})

describe('player', () => {
  it('plays HLS with hls.js, DASH with dash.js and files directly', () => {
    expect(engineFor('stream', 'application/x-mpegurl')).toBe('hls')
    expect(engineFor('stream', 'application/dash+xml')).toBe('dash')
    expect(engineFor('audio')).toBe('file')
  })

  it('picks the sharpest rendition, then the higher bit rate', () => {
    const renditions = [
      { width: 640, height: 360, bitrate: 1 },
      { width: 1080, height: 1920, bitrate: 5 },
      { width: 1920, height: 1080, bitrate: 9 },
    ]

    expect(bestRendition(renditions)).toBe(2)
  })

  it('chooses the best quality once, after the whole list arrives', async () => {
    const items = [{ height: 360, width: 640 }]
    const list = Object.assign(new EventTarget(), items, {
      length: 1,
      selectedIndex: -1,
    }) as unknown as RenditionList & Record<number, object> & { length: number }
    const watch = startAtBestQuality(() => list)

    watch()
    list[1] = { height: 720, width: 1280 }
    list.length = 2
    list.dispatchEvent(new Event('addrendition'))
    await settle()
    expect(list.selectedIndex).toBe(1)

    list.selectedIndex = -1
    list.dispatchEvent(new Event('addrendition'))
    watch()
    await settle()
    expect(list.selectedIndex).toBe(-1)
  })

  it('names audio tracks by label, language or number', () => {
    const names = audioNames([
      { index: 0, lang: 'fr' },
      { index: 1, lang: 'en', labels: [{ text: 'Commentary' }] },
      { index: 2, lang: 'und' },
      { index: 3, lang: 'fr' },
    ])

    expect(names).toEqual(['French', 'Commentary', 'Track 3', 'French (2)'])
  })

  it('lists DASH audio tracks and switches to the one chosen', () => {
    const dashTracks = [
      { index: 4, lang: 'en' },
      { index: 7, lang: 'fr' },
    ]
    let current = dashTracks[0]!
    let initialized = () => {}
    const events = new EventTarget()
    const audioTracks = Object.assign([] as { id?: string; enabled: boolean }[], {
      addEventListener: events.addEventListener.bind(events),
      removeEventListener: events.removeEventListener.bind(events),
      dispatchEvent: events.dispatchEvent.bind(events),
    })
    const media: DashMedia = {
      engine: {
        on: (_, listener) => (initialized = listener),
        getTracksFor: () => dashTracks,
        getCurrentTrackFor: () => current,
        setCurrentTrack: (track) => (current = track as (typeof dashTracks)[number]),
      },
      audioTracks,
      addAudioTrack: () => {
        const track = { enabled: false }
        audioTracks.push(track)
        return track
      },
      removeAudioTrack: () => {},
    }

    bridgeDashAudio(media)
    initialized()
    expect(audioTracks.map((track) => track.enabled)).toEqual([true, false])

    audioTracks[1]!.enabled = true
    audioTracks.dispatchEvent(new Event('change'))
    expect(current.lang).toBe('fr')
    expect(audioTracks.map((track) => track.enabled)).toEqual([false, true])
  })

  it('explains why something cannot be played', () => {
    expect(playbackError('hls', 'fragLoadError')).toContain('is missing')
    expect(playbackError('dash', 27)).toContain('is missing')
    expect(playbackError('hls', 'bufferAddCodecError')).toContain('cannot play')
    expect(playbackError('dash', 99)).toContain('(error 99)')
    expect(playbackError('file')).toBe("Windows can't play this file's format.")
  })
})

describe('totals', () => {
  it('counts each type, with streams as videos', () => {
    const result = totals([
      { kind: 'stream', size: 10 },
      { kind: 'video', size: 5 },
      { kind: 'audio', size: 2 },
      { kind: 'photo', size: 1 },
    ])

    expect(result.all).toEqual({ count: 4, size: 18 })
    expect(result.video).toEqual({ count: 2, size: 15 })
    expect(result.audio).toEqual({ count: 1, size: 2 })
    expect(result.photo).toEqual({ count: 1, size: 1 })
  })
})

describe('masonry', () => {
  it('limits extreme shapes and guesses unknown ones', () => {
    expect(aspect({ ...photo, width: 10000, height: 1000 })).toBe(0.5)
    expect(aspect({ kind: 'video', width: null, height: null })).toBe(9 / 16)
  })

  it('fits columns to the width and never overlaps cards', () => {
    const result = layout(
      Array.from({ length: 50 }, () => photo),
      1118,
    )

    expect(result.columns).toHaveLength(6)
    for (const column of result.columns) {
      column.slice(1).forEach((box, i) => {
        expect(box.top).toBe(column[i]!.top + column[i]!.thumbHeight + CAPTION + GAP)
      })
    }
  })

  it('returns only the cards near the screen, even in a large library', () => {
    const result = layout(
      Array.from({ length: 100_000 }, () => photo),
      1118,
    )

    const shown = visible(result, 1_000_000, 1_000_800)

    expect(shown.length).toBeGreaterThan(0)
    expect(shown.length).toBeLessThan(60)
    expect(shown.every((box) => box.top <= 1_000_800 && box.top + box.height >= 1_000_000)).toBe(
      true,
    )
  })

  it('handles an empty library or an unmeasured grid', () => {
    expect(layout([], 800).height).toBe(0)
    expect(layout([photo], Number.NaN).columns).toHaveLength(1)
  })
})

describe('thumbnail queue', () => {
  it('limits work and drops items that scrolled away', async () => {
    const started: number[] = []
    const finish: (() => void)[] = []
    const results = new Map<string, string | null>()
    const queue = createThumbnailQueue(
      (id) => {
        started.push(id)
        return new Promise((resolve) => finish.push(() => resolve(`url-${id}`)))
      },
      results,
      2,
    )

    queue.want([1, 2, 3, 4].map((id) => ({ id, version: 0 })))
    queue.want([{ id: 5, version: 0 }])
    expect(started).toEqual([1, 2])

    finish[0]!()
    await settle()

    expect(started).toEqual([1, 2, 5])
    expect(results.get('1:0')).toBe('url-1')
  })

  it('records failures so they are not retried while scrolling', async () => {
    let calls = 0
    const results = new Map<string, string | null>()
    const queue = createThumbnailQueue(() => {
      calls++
      return Promise.reject(new Error('broken'))
    }, results)

    queue.want([{ id: 1, version: 0 }])
    await settle()
    queue.want([{ id: 1, version: 0 }])

    expect(calls).toBe(1)
    expect(results.get('1:0')).toBeNull()
  })
})
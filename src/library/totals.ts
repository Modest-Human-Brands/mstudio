import type { Media } from './api'

export interface Total {
  count: number
  size: number
}

/** Counts the library by type. A stream counts as one video. */
export function totals(media: Pick<Media, 'kind' | 'size'>[]) {
  const empty = (): Total => ({ count: 0, size: 0 })
  const result = { all: empty(), photo: empty(), audio: empty(), video: empty() }
  for (const { kind, size } of media) {
    for (const total of [result.all, result[kind === 'stream' ? 'video' : kind]]) {
      total.count++
      total.size += size
    }
  }
  return result
}
/** What the grid shows: the library searched by name, filtered by type and sorted. */
import type { Media } from './api'

export type TypeFilter = 'all' | 'photo' | 'video' | 'audio'
export type SortBy = 'size' | 'date' | 'name'
/** A kind of media shown on a screen of its own. */
export type Category = Exclude<TypeFilter, 'all'>

/** What each category is called, and what its items are called. */
export const CATEGORIES: Record<Category, { title: string; items: string; one: string }> = {
  photo: { title: 'Photos', items: 'photos', one: 'photo' },
  video: { title: 'Videos', items: 'videos', one: 'video' },
  audio: { title: 'Music', items: 'tracks', one: 'track' },
}

export const TYPE_FILTERS: { value: TypeFilter; label: string }[] = [
  { value: 'all', label: 'All' },
  { value: 'photo', label: 'Photos' },
  { value: 'video', label: 'Videos' },
  { value: 'audio', label: 'Audio' },
]

export const SORTS: { value: SortBy; short: string; label: string }[] = [
  { value: 'size', short: 'Size', label: 'Size · largest first' },
  { value: 'date', short: 'Date', label: 'Date · newest first' },
  { value: 'name', short: 'Name', label: 'Name · A to Z' },
]

/** "clip2" comes before "clip10", and letter case does not matter. */
const names = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' })

/** The library arrives largest first, which items that tie keep. */
export function sortMedia<T extends Pick<Media, 'name' | 'date'>>(media: T[], by: SortBy) {
  if (by === 'size') return media
  return [...media].sort(
    by === 'date' ? (a, b) => b.date - a.date : (a, b) => names.compare(a.name, b.name),
  )
}

/** Names must contain every word typed. A stream counts as a video. */
export function filterMedia<T extends Pick<Media, 'name' | 'kind'>>(
  media: T[],
  query: string,
  type: TypeFilter,
) {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean)
  if (!words.length && type === 'all') return media
  return media.filter((item) => {
    if (type !== 'all' && (item.kind === 'stream' ? 'video' : item.kind) !== type) return false
    const name = item.name.toLowerCase()
    return words.every((word) => name.includes(word))
  })
}
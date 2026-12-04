import type { Media } from './api'

export const GAP = 16
export const PADDING_X = 12
export const PADDING_Y = 16
export const MIN_COLUMN = 160
/** The narrowest column for each position of the thumbnail size slider. */
export const SIZES = [100, 130, MIN_COLUMN, 210, 270]
/** The position the slider starts at. */
export const DEFAULT_SIZE = SIZES.indexOf(MIN_COLUMN)
/** Name and details under each thumbnail. */
export const CAPTION = 40

export interface Box {
  index: number
  left: number
  top: number
  width: number
  height: number
  thumbHeight: number
}

export interface Layout {
  columns: Box[][]
  height: number
}

interface Sized {
  width: number | null
  height: number | null
  kind: Media['kind']
}

/** Height divided by width, limited so panoramas and tall images stay usable. */
export function aspect({ width, height, kind }: Sized) {
  const fallback = kind === 'photo' ? 3 / 4 : 9 / 16
  const value = width && height ? height / width : fallback
  return Math.min(1.5, Math.max(0.5, value))
}

/** Places each item, in order, in the shortest column. */
export function layout(items: Sized[], containerWidth: number, minColumn = MIN_COLUMN): Layout {
  // The width can be missing before the grid has been measured.
  const usable = Math.max((containerWidth || 0) - PADDING_X * 2, MIN_COLUMN)
  const count = Math.max(1, Math.floor((usable + GAP) / (minColumn + GAP)))
  const width = (usable - GAP * (count - 1)) / count
  const columns: Box[][] = Array.from({ length: count }, () => [])
  const bottoms = Array.from({ length: count }, () => PADDING_Y)

  items.forEach((item, index) => {
    let column = 0
    for (let i = 1; i < count; i++) {
      if (bottoms[i]! < bottoms[column]!) column = i
    }
    const thumbHeight = Math.round(width * aspect(item))
    const height = thumbHeight + CAPTION
    const top = bottoms[column]!
    columns[column]!.push({
      index,
      left: PADDING_X + column * (width + GAP),
      top,
      width,
      height,
      thumbHeight,
    })
    bottoms[column] = top + height + GAP
  })

  return { columns, height: items.length ? Math.max(...bottoms) : 0 }
}

/** The boxes overlapping `from`..`to`, in library order. */
export function visible({ columns }: Layout, from: number, to: number) {
  const result: Box[] = []
  for (const column of columns) {
    let low = 0
    let high = column.length
    while (low < high) {
      const middle = (low + high) >> 1
      const box = column[middle]!
      if (box.top + box.height < from) low = middle + 1
      else high = middle
    }
    for (let i = low; i < column.length && column[i]!.top <= to; i++) {
      result.push(column[i]!)
    }
  }
  return result.sort((a, b) => a.index - b.index)
}
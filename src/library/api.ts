import { convertFileSrc, invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'

export interface Source {
  id: number
  path: string
  /** A drive's name. Empty for a folder. */
  label: string
  scanned: boolean
  count: number
  online: boolean
}

export interface Media {
  id: number
  /** The id of the source it belongs to. */
  source: number
  name: string
  /** A stream is an adaptive stream's many files, shown as one item. */
  kind: 'photo' | 'video' | 'audio' | 'stream'
  /** For a stream, all its files together. */
  size: number
  width: number | null
  height: number | null
  /** The length of a video, sound or stream in milliseconds. */
  duration: number | null
  /** A stream's qualities, such as "1080p", best first. */
  qualities: string[]
  /** A stream's pieces that no playlist describes. */
  incomplete: boolean
  /** How many files the item is made of. */
  files: number
  version: number
  cloud: boolean
}

export interface Snapshot {
  sources: Source[]
  media: Media[]
  scanning: number[]
  paused: boolean
  preparing: Preparing | null
}

/** Thumbnails being made for a source that can be disconnected. */
export interface Preparing {
  sourceId: number
  done: number
  total: number
}

/** A drive or folder the source picker offers. */
export interface Location {
  /** Tells apart two drives that have used the same letter. */
  id: string
  path: string
  name: string
  group: 'internal' | 'external' | 'network' | 'folder'
  detail: string
  removable: boolean
  used: number | null
  added: boolean
  available: boolean
  /** Ids of other locations whose scan would include this one. */
  inside: string[]
}

export interface ScanEvent {
  sourceId: number
  found: number
  skipped: number
  done: boolean
  error: string | null
}

export const getSnapshot = () => invoke<Snapshot>('library_snapshot')

export const getLocations = () => invoke<Location[]>('library_locations')

export const pickFolder = () => invoke<string | null>('library_pick_folder')

export const startScan = (ids: string[]) => invoke<void>('library_scan', { ids })

/** Scans one source again, or all of them when `id` is null. */
export const rescan = (id: number | null) => invoke<void>('library_rescan', { id })

export const checkSources = () => invoke<void>('library_check_sources')

/** A drive was disconnected or came back. */
export const onSources = (handler: () => void) => listen('library://sources', () => handler())

export const onPreparing = (handler: (preparing: Preparing | null) => void) =>
  listen<Preparing | null>('library://thumbnails', (event) => handler(event.payload))

export const setPaused = (paused: boolean) => invoke<void>('library_set_paused', { paused })

export const removeSource = (id: number) => invoke<void>('library_remove_source', { id })

export async function getThumbnail(id: number) {
  const path = await invoke<string | null>('library_thumbnail', { id })
  return path === null ? null : convertFileSrc(path)
}

export const onScan = (handler: (event: ScanEvent) => void) =>
  listen<ScanEvent>('library://scan', (event) => handler(event.payload))
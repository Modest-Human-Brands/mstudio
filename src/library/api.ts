import { convertFileSrc, invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'

export interface Source {
  id: number
  path: string
  scanned: boolean
  count: number
}

export interface Media {
  id: number
  name: string
  kind: 'photo' | 'video'
  size: number
  width: number | null
  height: number | null
  version: number
  cloud: boolean
}

export interface Snapshot {
  sources: Source[]
  media: Media[]
  scanning: number[]
  paused: boolean
}

/** A drive or folder the source picker offers. */
export interface Location {
  path: string
  name: string
  group: 'internal' | 'external' | 'network' | 'folder'
  detail: string
  removable: boolean
  used: number | null
  added: boolean
  available: boolean
  /** Other locations whose scan would include this one. */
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

export const startScan = (paths: string[]) => invoke<void>('library_scan', { paths })

export const setPaused = (paused: boolean) => invoke<void>('library_set_paused', { paused })

export const removeSource = (id: number) => invoke<void>('library_remove_source', { id })

export async function getThumbnail(id: number) {
  const path = await invoke<string | null>('library_thumbnail', { id })
  return path === null ? null : convertFileSrc(path)
}

export const onScan = (handler: (event: ScanEvent) => void) =>
  listen<ScanEvent>('library://scan', (event) => handler(event.payload))
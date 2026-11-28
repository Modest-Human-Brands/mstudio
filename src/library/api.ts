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
}

export interface ScanEvent {
  sourceId: number
  found: number
  skipped: number
  done: boolean
  error: string | null
}

export const getSnapshot = () => invoke<Snapshot>('library_snapshot')

export const addFolder = () => invoke<boolean>('library_add_folder')

export const removeSource = (id: number) => invoke<void>('library_remove_source', { id })

export async function getThumbnail(id: number) {
  const path = await invoke<string | null>('library_thumbnail', { id })
  return path === null ? null : convertFileSrc(path)
}

export const onScan = (handler: (event: ScanEvent) => void) =>
  listen<ScanEvent>('library://scan', (event) => handler(event.payload))
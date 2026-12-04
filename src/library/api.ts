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
  /** Given when its server needs the user to sign in again. */
  signIn?: Login | null
}

export interface Login {
  host: string
  user: string
}

/** A server that announced itself on the network. */
export interface Server {
  name: string
  host: string
  address: string | null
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
  /** When it says it was taken, or else when the file last changed. */
  date: number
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

/** What the viewer shows about an item, beyond what the grid already knows. */
export interface Details {
  /** Where to play it from. Missing for pieces without a playlist. */
  url?: string
  /** A stream's playlist type. */
  mime?: string
  /** "HLS", "DASH", "Stream pieces" or the file's extension. */
  format: string
  folder: string
  modified: number
}

const PLAYLIST_TYPES: Record<string, string> = {
  HLS: 'application/x-mpegurl',
  DASH: 'application/dash+xml',
}

/** Lets the viewer play one item, in place of any opened before. */
export async function openMedia(id: number): Promise<Details> {
  const found = await invoke<Omit<Details, 'url' | 'mime'> & { url: string | null }>(
    'library_open',
    { id },
  )
  // The address already spells out the path; only its start differs by platform.
  const url = found.url === null ? undefined : convertFileSrc('', 'media') + found.url
  return { ...found, url, mime: PLAYLIST_TYPES[found.format] }
}

export const closeMedia = () => invoke<void>('library_close')

/** Opens File Explorer with the item's file selected. */
export const revealMedia = (id: number) => invoke<void>('library_reveal', { id })

/** Opens the item's file in the app Windows has set for it. */
export const openOutside = (id: number) => invoke<void>('library_open_outside', { id })

export interface ScanEvent {
  sourceId: number
  found: number
  skipped: number
  done: boolean
  error: string | null
  /** For a scan that reached its end. */
  times: ScanTimes | null
}

/** Files whose details were read. Several are read at once. */
export interface Reads {
  count: number
  /** Milliseconds, added up over all of them. */
  time: number
}

/** Where a scan spent its time, in milliseconds, leaving out pauses. */
export interface ScanTimes {
  total: number
  folders: number
  listing: number
  details: number
  photos: Reads
  videos: Reads
  sounds: Reads
  streamFiles: Reads
  database: number
  grouping: number
}

export const getSnapshot = () => invoke<Snapshot>('library_snapshot')

export const getLocations = () => invoke<Location[]>('library_locations')

export const pickFolder = () => invoke<string | null>('library_pick_folder')

export const startScan = (ids: string[]) => invoke<void>('library_scan', { ids })

export const discoverServers = () => invoke<Server[]>('smb_discover')

/** Signs in and lists the server's shares. */
export const connectServer = (host: string, user: string, password: string) =>
  invoke<{ host: string; shares: string[] }>('smb_connect', { host, user, password })

/** Offers shares in the picker. Returns their paths. */
export const addShares = (host: string, shares: string[]) =>
  invoke<string[]>('smb_add_shares', { host, shares })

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

export type ConnectionKind = 'folder' | 'usb' | 'network'

export interface ConnectionTest {
  latencyMs: number
  /** Null if the source had no file on its drive to read. */
  bytesPerSecond: number | null
  /** When, in milliseconds. */
  at: number
}

/** How a source is reached. */
export interface Connection {
  id: number
  kind: ConnectionKind
  /** When a scan last finished, in milliseconds. */
  scannedAt: number | null
  test: ConnectionTest | null
}

export interface TestProgress {
  id: number
  /** The file being read. */
  file: string
  done: number
  total: number
}

export const getConnections = () => invoke<Connection[]>('connections_view')

/** Null if it was cancelled. */
export const testConnection = (id: number) =>
  invoke<ConnectionTest | null>('connections_test', { id })

export const cancelTest = () => invoke<void>('connections_cancel')

export const onTestProgress = (handler: (progress: TestProgress) => void) =>
  listen<TestProgress>('connections://test', (event) => handler(event.payload))
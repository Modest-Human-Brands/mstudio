/** Removing the unticked copies, only ever to the Recycle Bin. */
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'

export interface Tally {
  files: number
  bytes: number
  /** Drives or shares. */
  places: string[]
}

/** What the user is asked to confirm. */
export interface Preview {
  /** Starts exactly this removal; refused if anything changed. */
  token: string
  groups: number
  copies: number
  recycle: Tally
  /** Unticked copies on a network, which stay. */
  network: Tally
  /** Unticked copies that are offline or uncertain, which stay. */
  held: number
  kept: number
}

export interface Skipped {
  id: number
  name: string
  folder: string
  reason: string
}

export interface Removal {
  status: 'idle' | 'removing' | 'done' | 'stopped' | 'failed'
  paused: boolean
  /** True while a kept copy is being looked at. */
  checking: boolean
  now: string
  done: number
  total: number
  doneBytes: number
  totalBytes: number
  /** Copies moved to the Recycle Bin, with their files and bytes. */
  removed: number
  removedFiles: number
  removedBytes: number
  network: number
  /** Ticked copies beyond the one each group needs. */
  extraKept: number
  skippedCount: number
  /** The first of them. */
  skipped: Skipped[]
  /** The newest first. */
  recent: { ok: boolean; text: string }[]
  error: string | null
  /** Milliseconds. */
  elapsed: number
}

export const getPreview = () => invoke<Preview>('removal_preview')

export const start = (token: string) => invoke<void>('removal_start', { token })

/** Null tries every skipped copy again. */
export const retry = (ids: number[] | null) => invoke<void>('removal_retry', { ids })

export const setPaused = (paused: boolean) => invoke<void>('removal_pause', { paused })

export const stop = () => invoke<void>('removal_stop')

export const close = () => invoke<void>('removal_close')

export const getRemoval = () => invoke<Removal>('removal_view')

export const onChange = (handler: () => void) => listen('removal://changed', handler)
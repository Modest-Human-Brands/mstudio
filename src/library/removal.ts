/** Removing the unticked copies, to the Recycle Bin where there is one. */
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
  bytes: number
  /** Only ever to the Recycle Bin. */
  recycle: Tally
  /** On USB sticks and cards: deleted if Windows cannot use a Recycle Bin. */
  removable: Tally
  /** On a network: deleted permanently. */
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
  status: 'idle' | 'removing' | 'interrupted' | 'done' | 'stopped' | 'failed'
  paused: boolean
  /** True while a kept copy is being looked at. */
  checking: boolean
  now: string
  done: number
  total: number
  doneBytes: number
  totalBytes: number
  /** Copies wholly in the Recycle Bin, with their files and bytes. */
  recycled: number
  recycledFiles: number
  recycledBytes: number
  /** Copies deleted permanently, with their files and bytes. */
  deleted: number
  deletedFiles: number
  deletedBytes: number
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
  /** While interrupted: the drive or share that stopped answering. Null if MStudio closed. */
  lost: string | null
  /** While interrupted: what resuming would still do. */
  still: Pick<Preview, 'copies' | 'recycle' | 'removable' | 'network'> | null
  /** Copies a removal that was ended never reached. */
  notReached: number
  /** Files that got their names back, and those that still wait for them. */
  restored: number
  renamed: number
}

export const getPreview = () => invoke<Preview>('removal_preview')

export const start = (token: string) => invoke<void>('removal_start', { token })

/** Null tries every skipped copy again. */
export const retry = (ids: number[] | null) => invoke<void>('removal_retry', { ids })

export const setPaused = (paused: boolean) => invoke<void>('removal_pause', { paused })

export const stop = () => invoke<void>('removal_stop')

export const close = () => invoke<void>('removal_close')

export const resume = () => invoke<void>('removal_resume')

/** Gives up an interrupted removal. Nothing more is removed. */
export const end = () => invoke<void>('removal_end')

/** Closes MStudio once the copy being removed is done. */
export const quit = () => invoke<void>('removal_quit')

/** The window was asked to close while a removal runs. */
export const onCloseAsked = (handler: () => void) => listen('removal://close-asked', handler)

export const getRemoval = () => invoke<Removal>('removal_view')

export const onChange = (handler: () => void) => listen('removal://changed', handler)
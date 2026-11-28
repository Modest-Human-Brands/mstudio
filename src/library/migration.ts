import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'

export interface Setup {
  destination: string | null
  /** In the user's order of preference. */
  sources: SetupSource[]
}

export interface SetupSource {
  id: number
  included: boolean
  insideDestination: boolean
}

export interface Amount {
  count: number
  bytes: number
}

export interface Summary {
  /** Items on the chosen sources. */
  items: Amount
  toCopy: Amount
  /** Items whose contents the destination already has. */
  already: Amount
  /** Copies that need not be sent. */
  avoided: Amount
  kept: Amount
  free: number | null
  confirmed: number
  likely: number
  unchecked: number
  doubtful: number
  offline: number
  renamed: number
}

export interface Copy {
  key: string
  name: string
  folder: string
  /** Null for the destination's copy. */
  source: number | null
  online: boolean
  modified: number
  /** Its id in the library. */
  item: number | null
  /** The copy that would be sent to the destination. */
  chosen: boolean
  suggested: boolean
  /** Its original stays where it is. */
  kept: boolean
  /** Other addresses of this same file. */
  also: string[]
  /** It may be the same file as another copy, reached a second way. */
  doubtful: boolean
}

export interface Group {
  key: string
  /** False while only samples have been compared. */
  confirmed: boolean
  name: string
  stream: boolean
  size: number
  files: number
  /** Bytes that need not be sent. */
  saves: number
  inDestination: boolean
  copies: Copy[]
}

export interface Plan {
  summary: Summary
  /** The ones that save the most first. */
  groups: Group[]
  renames: { from: string; to: string }[]
}

export interface Progress {
  status: 'idle' | 'checking' | 'done' | 'stopped' | 'failed'
  paused: boolean
  stage: string
  done: number
  total: number
  /** True when `done` and `total` count bytes. */
  bytes: boolean
  error: string | null
  /** Only when asked for, and once there are results. */
  plan: Plan | null
  /** Files reached by two addresses, counted once. */
  sameFile: number
}

export const getSetup = () => invoke<Setup>('migrate_setup')

export const pickDestination = () => invoke<void>('migrate_pick_destination')

export const setSources = (order: number[], excluded: number[]) =>
  invoke<void>('migrate_set_sources', { order, excluded })

export const start = () => invoke<void>('migrate_start')

export const stop = () => invoke<void>('migrate_stop')

export const setPaused = (paused: boolean) => invoke<void>('migrate_pause', { paused })

export const getProgress = (withPlan: boolean) => invoke<Progress>('migrate_view', { withPlan })

export const chooseCopy = (key: string) => invoke<void>('migrate_choose', { key })

export const keepCopy = (key: string, kept: boolean) => invoke<void>('migrate_keep', { key, kept })

export const revealCopy = (key: string) => invoke<void>('migrate_reveal', { key })

export const onChange = (handler: () => void) => listen('migrate://changed', () => handler())
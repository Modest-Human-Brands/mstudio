import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'

/** The two uses of a check. Each keeps its own choices and results. */
export type Flow = 'duplicates' | 'migration'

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

export const getSetup = (flow: Flow) => invoke<Setup>('migrate_setup', { flow })

/** Takes an offered location, by its id. */
export const setDestination = (id: string) => invoke<void>('migrate_set_destination', { id })

export const setSources = (flow: Flow, order: number[], excluded: number[]) =>
  invoke<void>('migrate_set_sources', { flow, order, excluded })

export const start = (flow: Flow) => invoke<void>('migrate_start', { flow })

export const stop = (flow: Flow) => invoke<void>('migrate_stop', { flow })

export const setPaused = (flow: Flow, paused: boolean) =>
  invoke<void>('migrate_pause', { flow, paused })

export const getProgress = (flow: Flow, withPlan: boolean) =>
  invoke<Progress>('migrate_view', { flow, withPlan })

export const chooseCopy = (key: string) => invoke<void>('migrate_choose', { key })

export const keepCopy = (key: string, kept: boolean) => invoke<void>('migrate_keep', { key, kept })

export const revealCopy = (flow: Flow, key: string) => invoke<void>('migrate_reveal', { flow, key })

export const onChange = (flow: Flow, handler: () => void) =>
  listen<Flow>('migrate://changed', ({ payload }) => payload === flow && handler())
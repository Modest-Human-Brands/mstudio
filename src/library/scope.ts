/** What the source picker's ticked boxes amount to. */
import type { Location } from './api'
import { formatBytes } from './format'

export type Ticked = ReadonlySet<string>

/** The ticked location whose scan already includes this one. */
export const includedIn = (location: Location, ticked: Ticked) =>
  location.inside.find((id) => ticked.has(id))

export const canTick = (location: Location) => location.available || location.added

export function summary(locations: Location[], ticked: Ticked) {
  const chosen = locations.filter(
    (location) => ticked.has(location.id) && !includedIn(location, ticked),
  )
  const count = `${chosen.length} ${chosen.length === 1 ? 'location' : 'locations'} selected`
  const bytes = chosen.reduce((sum, location) => sum + (location.used ?? 0), 0)
  if (!bytes) return count
  // The size of a folder or share is not known without scanning it.
  const folders = chosen.some((location) => location.used === null)
  return `${count} · about ${formatBytes(bytes)}${folders ? ' plus chosen folders' : ''} to scan`
}

/** Library sources that confirming these ticks would remove. */
export const removals = (locations: Location[], ticked: Ticked) =>
  locations.filter(
    (location) => location.added && !ticked.has(location.id) && !includedIn(location, ticked),
  )

export const startsTicked = (location: Location, firstRun: boolean) =>
  location.added || (firstRun && location.group === 'internal' && location.available)
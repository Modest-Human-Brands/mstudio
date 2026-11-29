/** Which copies Duplicates keeps and Migration sends, and what that changes. */
import type { Copy, Group } from './migration'

/** The ticked copies. A group the user has not changed keeps the suggested one. */
export function keptKeys(group: Group): Set<string> {
  const ticked = group.copies.filter((copy) => copy.kept)
  const first = group.copies.find((copy) => copy.suggested) ?? group.copies[0]
  return new Set((ticked.length ? ticked : first ? [first] : []).map((copy) => copy.key))
}

/** What the next step would do with a copy. */
export type Fate = 'keep' | 'remove' | 'stays'

/**
 * An unticked copy is only removable once its group is read completely, and
 * never while it is offline or may be the very file that is kept.
 */
export function fate(group: Group, copy: Copy, kept = keptKeys(group)): Fate {
  if (kept.has(copy.key)) return 'keep'
  return group.confirmed && copy.online && !copy.doubtful ? 'remove' : 'stays'
}

export function freedBy(group: Group): number {
  const kept = keptKeys(group)
  return group.size * group.copies.filter((copy) => fate(group, copy, kept) === 'remove').length
}

/**
 * The kept copies after ticking or unticking one, or null when that would leave
 * none.
 */
export function ticked(group: Group, key: string, on: boolean): string[] | null {
  const kept = keptKeys(group)
  if (on) kept.add(key)
  else kept.delete(key)
  return kept.size ? [...kept] : null
}

/**
 * Ticks only the copy on one source in every confirmed group that has it there.
 * Other groups stay as they are. Where the source has several copies, the first
 * is the one the keep rule prefers.
 */
export function preferSource(groups: Group[], source: number) {
  /** The kept copies of each group that would change. */
  const changes: string[][] = []
  /** What puts those groups back: their own ticks, or none. */
  const undo = { groups: [] as string[][], cleared: [] as string[] }
  let having = 0
  let confirmed = 0
  let freed = 0
  for (const group of groups) {
    if (!group.confirmed) continue
    confirmed++
    const kept = keptKeys(group)
    const pick = group.copies.find((copy) => copy.source === source && copy.online)
    if (pick) having++
    const next = pick ? new Set([pick.key]) : kept
    freed += group.size * group.copies.filter((c) => fate(group, c, next) === 'remove').length
    if (!pick || (kept.size === 1 && kept.has(pick.key))) continue
    changes.push([pick.key])
    const own = group.copies.filter((copy) => copy.kept).map((copy) => copy.key)
    if (own.length) undo.groups.push(own)
    else undo.cleared.push(...group.copies.map((copy) => copy.key))
  }
  return { changes, undo, having, without: confirmed - having, freed }
}

/** What a move would do with a copy. `there` is the destination's own. */
export type SendFate = 'send' | 'remove' | 'stays' | 'there'

export function sendFate(group: Group, copy: Copy): SendFate {
  if (copy.source === null) return 'there'
  if (copy.chosen) return 'send'
  if (copy.kept) return 'stays'
  return group.confirmed && copy.online && !copy.doubtful ? 'remove' : 'stays'
}

/**
 * Sends the copy on one source in every confirmed group that has it there and
 * still has something to send. Other groups stay as they are.
 */
export function sendFrom(groups: Group[], source: number) {
  const changes: string[] = []
  /** What puts those groups back: their earlier choice, or none. */
  const undo = { chosen: [] as string[], cleared: [] as string[] }
  let having = 0
  let sending = 0
  for (const group of groups) {
    if (!group.confirmed || group.inDestination) continue
    sending++
    // Copies come in the order the send rule prefers them.
    const there = group.copies.filter((copy) => copy.source === source && copy.online)
    const pick = there.find((copy) => copy.suggested) ?? there[0]
    if (!pick) continue
    having++
    if (there.some((copy) => copy.chosen)) continue
    changes.push(pick.key)
    const before = group.copies.find((copy) => copy.chosen)
    if (before && !before.suggested) undo.chosen.push(before.key)
    else undo.cleared.push(...group.copies.map((copy) => copy.key))
  }
  return { changes, undo, having, without: sending - having }
}

/** A path's folders, each with the separator before it. */
const folders = (path: string) => path.split(/(?=[\\/])/)

/**
 * Splits each folder where it stops differing from the others: the end that
 * they all share can be shown quietly.
 */
export function markDifferences(paths: string[]): { own: string; shared: string }[] {
  const parts = paths.map(folders)
  let common = 0
  // Something of every path is always left to tell it apart.
  const most = Math.min(...parts.map((part) => part.length - 1))
  while (
    paths.length > 1 &&
    common < most &&
    parts.every((part) => part.at(-1 - common) === parts[0]!.at(-1 - common))
  ) {
    common++
  }
  return parts.map((part) => ({
    own: part.slice(0, part.length - common).join(''),
    shared: part.slice(part.length - common).join(''),
  }))
}
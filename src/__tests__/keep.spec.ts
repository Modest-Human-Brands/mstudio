import { describe, it, expect } from 'vite-plus/test'

import {
  fate,
  freedBy,
  markDifferences,
  preferSource,
  sendFate,
  sendFrom,
  ticked,
} from '../library/keep'
import type { Copy, Group } from '../library/migration'

const copy = (key: string, changes: Partial<Copy> = {}): Copy => ({
  key,
  name: `${key}.mp4`,
  folder: `D:\\${key}`,
  source: 1,
  online: true,
  modified: 0,
  item: null,
  chosen: false,
  suggested: false,
  kept: false,
  also: [],
  doubtful: false,
  reason: null,
  reach: 'local',
  ...changes,
})

const group = (copies: Copy[], confirmed = true): Group => ({
  key: 'g',
  confirmed,
  name: 'a.mp4',
  stream: false,
  size: 10,
  files: 1,
  saves: 0,
  inDestination: false,
  copies,
})

describe('which copies are kept', () => {
  const copies = [
    copy('a'),
    copy('b', { suggested: true }),
    copy('c', { online: false }),
    copy('d', { doubtful: true }),
  ]

  it('removes only unticked copies that can be checked', () => {
    const found = group(copies)
    expect(copies.map((each) => fate(found, each))).toEqual(['remove', 'keep', 'stays', 'stays'])
    expect(freedBy(found)).toBe(10)
    // Samples alone never make a copy removable.
    expect(freedBy(group(copies, false))).toBe(0)
  })

  it('never leaves a group without a kept copy', () => {
    const found = group(copies)
    expect(ticked(found, 'b', false)).toBeNull()
    expect(ticked(found, 'a', true)).toEqual(['b', 'a'])
  })

  it('keeps one source wherever it can, and remembers how to undo it', () => {
    const ticks = group([copy('a', { suggested: true }), copy('b', { source: 2 })])
    const own = group([
      copy('c', { kept: true }),
      copy('d', { source: 2 }),
      copy('e', { source: 2 }),
    ])
    const without = group([copy('f'), copy('g')])
    const offline = group([copy('h'), copy('i', { source: 2, online: false })])

    expect(preferSource([ticks, own, without, offline, group([copy('j')], false)], 2)).toEqual({
      changes: [['b'], ['d']],
      undo: { groups: [['c']], cleared: ['a', 'b'] },
      having: 2,
      without: 2,
      freed: 40,
    })
  })

  it('sends one source wherever something is still to be sent', () => {
    const suggested = copy('a', { chosen: true, suggested: true })
    const other = copy('b', { source: 2 })
    const own = group([
      copy('c', { suggested: true }),
      copy('d', { source: 2, chosen: true }),
      copy('e', { source: 3 }),
    ])
    const there = { ...group([copy('f', { source: null }), copy('g', { source: 3 })]) }
    there.inDestination = true

    expect(sendFrom([group([suggested, other]), own, there], 2)).toEqual({
      changes: ['b'],
      undo: { chosen: [], cleared: ['a', 'b'] },
      having: 2,
      without: 0,
    })
    // An earlier choice of the user's own is put back.
    expect(sendFrom([own], 3).undo).toEqual({ chosen: ['d'], cleared: [] })
    expect(sendFate(there, there.copies[0]!)).toBe('there')
    expect(sendFate(own, own.copies[1]!)).toBe('send')
    expect(sendFate(own, own.copies[2]!)).toBe('remove')
    expect(sendFate(own, copy('h', { kept: true }))).toBe('stays')
  })

  it('sets apart the folders that differ', () => {
    expect(markDifferences(['E:\\one\\clips', 'F:\\two\\clips'])).toEqual([
      { own: 'E:\\one', shared: '\\clips' },
      { own: 'F:\\two', shared: '\\clips' },
    ])
  })
})
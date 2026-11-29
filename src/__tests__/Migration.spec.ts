import { afterEach, describe, it, expect } from 'vite-plus/test'
import { flushPromises, mount } from '@vue/test-utils'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { createPinia } from 'pinia'
import type { Component } from 'vue'

import DuplicatesView from '../components/DuplicatesView.vue'
import MigrationView from '../components/MigrationView.vue'
import { useLibraryStore } from '../stores/library'
import type { Copy, Progress, Setup } from '../library/migration'

const copy = (key: string, source: number | null, chosen = false): Copy => ({
  key,
  name: `${key}.mp4`,
  folder: `D:\\${key}`,
  source,
  online: true,
  modified: 0,
  item: null,
  chosen,
  suggested: chosen,
  kept: false,
  also: [],
  doubtful: false,
  reason: null,
  reach: 'local',
})

const amount = (count: number, bytes: number) => ({ count, bytes })

const results: Progress = {
  status: 'done',
  paused: false,
  stage: 'Checking matches completely',
  done: 0,
  total: 0,
  bytes: true,
  error: null,
  sameFile: 0,
  elapsed: 0,
  live: {
    items: 3,
    sources: 2,
    shared: 2,
    matched: 2,
    read: 0,
    groups: 1,
    groupsDone: 0,
    groupSources: [],
    reading: [],
    recent: [],
  },
  plan: {
    summary: {
      items: amount(3, 3072),
      toCopy: amount(2, 2048),
      already: amount(0, 0),
      avoided: amount(1, 1024),
      kept: amount(0, 0),
      free: 1024,
      confirmed: 1,
      likely: 0,
      unchecked: 0,
      doubtful: 0,
      offline: 0,
      renamed: 1,
    },
    groups: [
      {
        key: 'abc',
        confirmed: true,
        name: 'first.mp4',
        stream: false,
        size: 1024,
        files: 1,
        saves: 1024,
        inDestination: false,
        copies: [copy('first', 1, true), copy('second', 2)],
      },
    ],
    renames: [{ from: 'D:\\a\\x.jpg', to: 'x (2).jpg' }],
  },
}

const idle: Progress = { ...results, status: 'idle', stage: '', bytes: false, plan: null }

const location = (path: string, available: boolean) => ({
  id: `volume|${path}`,
  path,
  name: path,
  group: 'internal',
  detail: 'Internal SSD',
  removable: false,
  used: null,
  added: false,
  available,
  inside: [],
})
const locations = [location('E:\\', true), location('F:\\', false)]

const commands: [string, unknown][] = []

async function render(setup: Setup, progress: Progress, view: Component = MigrationView) {
  commands.length = 0
  mockIPC(
    (command, args) => {
      commands.push([command, args])
      if (command === 'migrate_setup') return setup
      if (command === 'library_locations') return locations
      return command === 'migrate_view' ? progress : null
    },
    { shouldMockEvents: true },
  )
  const pinia = createPinia()
  useLibraryStore(pinia).sources = [1, 2].map((id) => ({
    id,
    path: `D:\\source${id}`,
    label: '',
    scanned: true,
    count: id,
    online: true,
  }))
  const wrapper = mount(view, { global: { plugins: [pinia] }, attachTo: document.body })
  await flushPromises()
  const click = async (text: string) => {
    await wrapper
      .findAll('button')
      .find((button) => button.text() === text)!
      .trigger('click')
    await flushPromises()
  }
  return { wrapper, click }
}

const choices = [1, 2].map((id) => ({ id, included: true, insideDestination: false }))

describe('Migration and Duplicates', () => {
  afterEach(() => {
    clearMocks()
    document.body.innerHTML = ''
  })

  it('takes the destination from the offered locations', async () => {
    const { wrapper, click } = await render({ destination: null, sources: choices }, idle)

    expect(wrapper.text()).toContain('copies, moves and deletes nothing')
    const check = wrapper.findAll('button').find((b) => b.text() === 'Check for duplicates')!
    expect(check.attributes('disabled')).toBeDefined()

    await click('Choose destination')
    const radios = wrapper.findAll('input[type=radio]')
    // An offline drive cannot take anything.
    expect(radios[1]!.attributes('disabled')).toBeDefined()
    await radios[0]!.setValue(true)
    await click('Use as destination')

    expect(commands).toContainEqual(['migrate_set_destination', { id: 'volume|E:\\' }])
    expect(wrapper.find('[aria-label="Choose the destination"]').exists()).toBe(false)
    wrapper.unmount()
  })

  it('saves the order and the ticks of the sources, and offers to add one', async () => {
    const { wrapper, click } = await render({ destination: 'E:\\', sources: choices }, idle)

    await wrapper.get('[aria-label="Reorder source2"]').trigger('keydown', { key: 'ArrowUp' })
    await flushPromises()
    await wrapper.findAll('input[type=checkbox]')[1]!.setValue(false)
    await flushPromises()

    expect(commands).toContainEqual([
      'migrate_set_sources',
      { flow: 'migration', order: [2, 1], excluded: [] },
    ])
    // The mocked setup stays in its first order.
    expect(commands).toContainEqual([
      'migrate_set_sources',
      { flow: 'migration', order: [1, 2], excluded: [2] },
    ])

    await click('Add source')
    expect(useLibraryStore().pickerOpen).toBe(true)
    wrapper.unmount()
  })

  it('shows what a move would do, and lets the copies be changed', async () => {
    const setup = { destination: 'E:\\Library', sources: choices }
    const { wrapper, click } = await render(setup, results)

    const text = wrapper.text()
    expect(text).toContain('to copy · 2 items')
    expect(text).toContain('free at the destination · 1.0 KB short')
    expect(text).toContain('1.0 KB short: free space')
    expect(text).toContain('SEND')
    expect(text).toContain('REMOVE')
    const move = wrapper.findAll('button').find((b) => b.text() === 'Move 2.0 KB')!
    expect(move.attributes('disabled')).toBeDefined()

    await click('1 item would get a number added')
    expect(wrapper.text()).toContain('x (2).jpg')

    expect(wrapper.text()).toContain('D:\\second')
    await wrapper.get('[aria-label^="Send second.mp4"]').setValue(true)
    await flushPromises()
    await wrapper.get('[aria-label^="Keep original second.mp4"]').setValue(true)
    await flushPromises()

    // Apply to all sends one source's copies, and Undo takes the choice back.
    await click('Apply to all…')
    await wrapper.findAll('[role=dialog] input[type=radio]')[1]!.setValue(true)
    await click('Apply to 1 group')
    expect(wrapper.text()).toContain('copies are now sent in 1 group.')
    await click('Undo')
    await wrapper
      .findAll('button')
      .filter((b) => b.text() === 'Show in folder')[1]!
      .trigger('click')
    await click('Check again')

    expect(
      commands.filter(([command]) => command === 'migrate_choose').map(([, args]) => args),
    ).toEqual([
      { chosen: ['second'], cleared: [] },
      { chosen: ['second'], cleared: [] },
      { chosen: [], cleared: ['first', 'second'] },
    ])
    expect(commands).toContainEqual(['migrate_keep', { key: 'second', kept: true }])
    expect(commands).toContainEqual(['migrate_reveal', { flow: 'migration', key: 'second' }])
    expect(commands).toContainEqual(['migrate_start', { flow: 'migration' }])
    wrapper.unmount()
  })

  it('can pause and stop a running check', async () => {
    const running: Progress = { ...results, status: 'checking', done: 512, total: 1024 }
    const { wrapper, click } = await render({ destination: 'E:\\', sources: choices }, running)

    expect(wrapper.text()).toContain('50% · Estimating time left… · 512 B of 1.0 KB read')
    expect(wrapper.text()).toContain('Checking matches completely')
    await click('Pause')
    await click('Stop')

    expect(commands).toContainEqual(['migrate_pause', { flow: 'migration', paused: true }])
    expect(commands).toContainEqual(['migrate_stop', { flow: 'migration' }])
    wrapper.unmount()
  })

  it('reviews duplicates, saving which copies are kept', async () => {
    const setup = { destination: null, sources: choices }
    const { wrapper, click } = await render(setup, results, DuplicatesView)
    const keep = (key: string) => wrapper.get(`[aria-label^="Keep ${key}.mp4"]`)

    expect(wrapper.text()).toContain('1 duplicate group · 1.0 KB can be freed')
    expect(wrapper.text()).toContain('KEEP')
    expect(wrapper.text()).toContain('REMOVE')
    expect(wrapper.text()).not.toContain('Leave original in place')
    // The only kept copy cannot be unticked. Removal is reviewed before it starts.
    expect(keep('first').attributes('disabled')).toBeDefined()
    const removal = wrapper.findAll('button').find((b) => b.text().startsWith('Review removal'))!
    await removal.trigger('click')
    await flushPromises()
    expect(commands.map(([command]) => command)).toContain('removal_preview')
    expect(commands.map(([command]) => command)).not.toContain('removal_start')

    await keep('second').setValue(true)
    await flushPromises()
    expect(wrapper.text()).toContain('0 B can be freed')
    expect(removal.attributes('disabled')).toBeDefined()
    await keep('first').setValue(false)
    await flushPromises()
    window.dispatchEvent(new KeyboardEvent('keydown', { key: '1' }))
    await flushPromises()
    expect(
      commands.filter(([command]) => command === 'duplicates_keep').map(([, args]) => args),
    ).toEqual([
      { groups: [['first', 'second']], cleared: [] },
      { groups: [['second']], cleared: [] },
      { groups: [['first']], cleared: [] },
    ])

    // Apply to all keeps one source's copies, and Undo puts the ticks back.
    commands.length = 0
    await click('Apply to all…')
    const sources = wrapper.findAll('[role=dialog] input[type=radio]')
    await sources[1]!.setValue(true)
    await click('Apply to 1 group')
    expect(wrapper.text()).toContain('copies are now kept in 1 group.')
    await click('Undo')
    expect(
      commands.filter(([command]) => command === 'duplicates_keep').map(([, args]) => args),
    ).toEqual([
      { groups: [['second']], cleared: [] },
      { groups: [['first']], cleared: [] },
    ])
    expect(wrapper.text()).not.toContain('Undo')

    await wrapper
      .findAll('button')
      .filter((b) => b.text() === 'Show in folder')[1]!
      .trigger('click')
    expect(commands).toContainEqual(['migrate_reveal', { flow: 'duplicates', key: 'second' }])

    await wrapper.get('input[type=search]').setValue('nothing like this')
    expect(wrapper.text()).toContain('No group matches.')

    await click('Edit sources')
    expect(wrapper.text()).not.toContain('Destination')
    expect(wrapper.text()).toContain('This check covers')
    await wrapper.findAll('input[type=checkbox]')[1]!.setValue(false)
    await flushPromises()
    await click('Check for duplicates')

    expect(commands).toContainEqual([
      'migrate_set_sources',
      { flow: 'duplicates', order: [1, 2], excluded: [2] },
    ])
    expect(commands).toContainEqual(['migrate_start', { flow: 'duplicates' }])
    wrapper.unmount()
  })

  it('shows the files while duplicates are being checked', async () => {
    const running: Progress = {
      ...results,
      status: 'checking',
      stage: 'Comparing samples',
      done: 512,
      total: 1024,
      live: {
        ...results.live,
        reading: [{ id: 1, name: 'now.mp4', folder: 'clips', source: 1, size: 1024, done: 0 }],
        recent: [{ name: 'seen.jpg', folder: 'photos', source: 2, outcome: 'offline' }],
      },
    }
    const setup = { destination: null, sources: choices }
    const { wrapper, click } = await render(setup, running, DuplicatesView)

    expect(wrapper.text()).toContain('now.mp4')
    expect(wrapper.text()).toContain('seen.jpg')
    expect(wrapper.text()).toContain('Offline and not read before, left out')
    await click('Pause')
    await click('Stop')

    expect(commands).toContainEqual(['migrate_pause', { flow: 'duplicates', paused: true }])
    expect(commands).toContainEqual(['migrate_stop', { flow: 'duplicates' }])
    wrapper.unmount()
  })
})
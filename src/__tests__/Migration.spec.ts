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
    const check = wrapper.get('[aria-label="Check for duplicates"]')
    expect(check.attributes('disabled')).toBeDefined()

    await wrapper
      .findAll('button')
      .find((button) => button.text().startsWith('Choose destination'))!
      .trigger('click')
    await flushPromises()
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

    await click('+ Add source')
    expect(useLibraryStore().pickerOpen).toBe(true)
    wrapper.unmount()
  })

  it('shows what a move would do, and lets the copies be changed', async () => {
    const setup = { destination: 'E:\\Library', sources: choices }
    const { wrapper, click } = await render(setup, results)

    const text = wrapper.text()
    expect(text).toContain('2.0 KB')
    expect(text).toContain('free · 1.0 KB short')
    expect(text).toContain('1 group confirmed')
    expect(text).toContain('E:\\Library')
    const circle = wrapper.get('[aria-label="1 duplicate group. Check again"]')

    await click('1 item would get a number added')
    expect(wrapper.text()).toContain('x (2).jpg')

    expect(wrapper.text()).toContain('D:\\second')
    await wrapper.findAll('input[type=radio]')[1]!.setValue(true)
    await flushPromises()
    await wrapper
      .findAll('label')
      .filter((label) => label.text() === 'Leave original in place')[1]!
      .get('input')
      .setValue(true)
    await flushPromises()
    await wrapper
      .findAll('button')
      .filter((b) => b.text() === 'Show in folder')[1]!
      .trigger('click')
    await circle.trigger('click')
    await flushPromises()

    expect(commands).toContainEqual(['migrate_choose', { key: 'second' }])
    expect(commands).toContainEqual(['migrate_keep', { key: 'second', kept: true }])
    expect(commands).toContainEqual(['migrate_reveal', { flow: 'migration', key: 'second' }])
    expect(commands).toContainEqual(['migrate_start', { flow: 'migration' }])
    wrapper.unmount()
  })

  it('can pause and stop a running check', async () => {
    const running: Progress = { ...results, status: 'checking', done: 512, total: 1024 }
    const { wrapper, click } = await render({ destination: 'E:\\', sources: choices }, running)

    expect(wrapper.text()).toContain('50% · Estimating time left… · 512 B of 1.0 KB read')
    const circle = wrapper.get('[aria-label="Checking for duplicates, 50%"]')
    expect(circle.attributes('disabled')).toBeDefined()
    await click('Pause')
    await click('Stop')

    expect(commands).toContainEqual(['migrate_pause', { flow: 'migration', paused: true }])
    expect(commands).toContainEqual(['migrate_stop', { flow: 'migration' }])
    wrapper.unmount()
  })

  it('finds duplicates without a destination and offers nothing that moves them', async () => {
    const setup = { destination: null, sources: choices }
    const { wrapper, click } = await render(setup, results, DuplicatesView)

    expect(wrapper.text()).toContain('1 duplicate group · 1.0 KB in extra copies')
    expect(wrapper.text()).toContain('Suggested to keep')
    expect(wrapper.find('input[type=radio]').exists()).toBe(false)
    expect(wrapper.text()).not.toContain('Leave original in place')
    await wrapper
      .findAll('button')
      .filter((b) => b.text() === 'Show in folder')[1]!
      .trigger('click')

    await click('Edit sources')
    expect(wrapper.text()).not.toContain('Destination')
    expect(wrapper.text()).toContain('1st')
    await wrapper.findAll('input[type=checkbox]')[1]!.setValue(false)
    await flushPromises()
    await click('Check again')

    expect(commands).toContainEqual(['migrate_reveal', { flow: 'duplicates', key: 'second' }])
    expect(commands).toContainEqual([
      'migrate_set_sources',
      { flow: 'duplicates', order: [1, 2], excluded: [2] },
    ])
    expect(commands).toContainEqual(['migrate_start', { flow: 'duplicates' }])
    wrapper.unmount()
  })
})
import { afterEach, describe, it, expect } from 'vite-plus/test'
import { flushPromises, mount } from '@vue/test-utils'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { createPinia } from 'pinia'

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

const commands: [string, unknown][] = []

async function render(setup: Setup, progress: Progress) {
  commands.length = 0
  mockIPC(
    (command, args) => {
      commands.push([command, args])
      if (command === 'migrate_setup') return setup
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
  const wrapper = mount(MigrationView, { global: { plugins: [pinia] }, attachTo: document.body })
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

describe('Duplicates and move', () => {
  afterEach(() => {
    clearMocks()
    document.body.innerHTML = ''
  })

  it('needs a destination, and saves the order of the sources', async () => {
    const { wrapper, click } = await render({ destination: null, sources: choices }, idle)

    expect(wrapper.text()).toContain('copies, moves and deletes nothing')
    const check = wrapper.findAll('button').find((b) => b.text() === 'Check for duplicates')!
    expect(check.attributes('disabled')).toBeDefined()

    await click('Choose folder…')
    await wrapper.get('[aria-label="Move source2 up"]').trigger('click')
    await flushPromises()
    await wrapper.findAll('input[type=checkbox]')[1]!.setValue(false)
    await flushPromises()

    expect(commands.map(([name]) => name)).toContain('migrate_pick_destination')
    expect(commands).toContainEqual(['migrate_set_sources', { order: [2, 1], excluded: [] }])
    expect(commands).toContainEqual(['migrate_set_sources', { order: [1, 2], excluded: [2] }])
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

    await click('1 item would get a number added')
    expect(wrapper.text()).toContain('x (2).jpg')

    expect(wrapper.text()).toContain('D:\\second')
    await wrapper.findAll('input[type=radio]')[1]!.setValue(true)
    await flushPromises()
    await wrapper.findAll('input[type=checkbox]')[1]!.setValue(true)
    await flushPromises()
    await wrapper
      .findAll('button')
      .filter((b) => b.text() === 'Show in folder')[1]!
      .trigger('click')
    await click('Check again')

    expect(commands).toContainEqual(['migrate_choose', { key: 'second' }])
    expect(commands).toContainEqual(['migrate_keep', { key: 'second', kept: true }])
    expect(commands).toContainEqual(['migrate_reveal', { key: 'second' }])
    expect(commands).toContainEqual(['migrate_start', {}])
    wrapper.unmount()
  })

  it('can pause and stop a running check', async () => {
    const running: Progress = { ...results, status: 'checking', done: 512, total: 1024 }
    const { wrapper, click } = await render({ destination: 'E:\\', sources: choices }, running)

    expect(wrapper.text()).toMatch(/Checking matches completely\s*· 512 B of 1\.0 KB/)
    await click('Pause')
    await click('Stop')

    expect(commands).toContainEqual(['migrate_pause', { paused: true }])
    expect(commands).toContainEqual(['migrate_stop', {}])
    wrapper.unmount()
  })
})
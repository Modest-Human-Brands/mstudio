import { afterEach, describe, it, expect } from 'vite-plus/test'
import { flushPromises, mount } from '@vue/test-utils'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { createPinia } from 'pinia'

import RemovalConfirm from '../components/RemovalConfirm.vue'
import RemovalScreen from '../components/RemovalScreen.vue'
import type { Preview, Removal } from '../library/removal'
import { useRemovalStore } from '../stores/removal'

const preview: Preview = {
  token: 'abc',
  groups: 2,
  copies: 3,
  recycle: { files: 3, bytes: 3072, places: ['D:', 'E:'] },
  network: { files: 2, bytes: 2048, places: ['\\\\nas\\media'] },
  held: 1,
  kept: 2,
}

const done: Removal = {
  status: 'done',
  paused: false,
  checking: false,
  now: '',
  done: 3,
  total: 3,
  doneBytes: 3072,
  totalBytes: 3072,
  removed: 2,
  removedFiles: 2,
  removedBytes: 2048,
  network: 2,
  extraKept: 1,
  skippedCount: 1,
  skipped: [{ id: 7, name: 'clip.mp4', folder: 'D:\\a', reason: 'access was denied' }],
  recent: [],
  error: null,
  elapsed: 4000,
}

const button = (wrapper: ReturnType<typeof mount>, text: string) =>
  wrapper.findAll('button').find((b) => b.text() === text)!

describe('Removing duplicates', () => {
  afterEach(() => {
    clearMocks()
    document.body.innerHTML = ''
  })

  it('says what will move and what stays before it asks', async () => {
    const wrapper = mount(RemovalConfirm, { props: { preview }, attachTo: document.body })
    const text = wrapper.text()

    expect(text).toContain('Move 3 extra copies (3.0 KB) to the Recycle Bin?')
    expect(text).toContain('3 files on D: and E:')
    expect(text).toContain('Stay: a network has no Recycle Bin2 files on \\\\nas\\media')
    expect(text).toContain('Stay: offline or uncertain1 copy')
    // Enter must not remove anything by habit.
    expect(document.activeElement).toBe(wrapper.get('[role=dialog]').element)

    await button(wrapper, 'Move to Recycle Bin').trigger('click')
    expect(wrapper.emitted('confirm')).toHaveLength(1)

    await wrapper.setProps({ preview: { ...preview, copies: 0 } })
    expect(wrapper.text()).toContain('Nothing can be moved to the Recycle Bin')
    expect(button(wrapper, 'Move to Recycle Bin').attributes('disabled')).toBeDefined()
    wrapper.unmount()
  })

  it('reports what happened and tries skipped copies again', async () => {
    const commands: [string, unknown][] = []
    let view = done
    mockIPC(
      (command, args) => {
        commands.push([command, args])
        if (command === 'removal_view') return view
        if (command === 'removal_preview') return preview
        if (command === 'migrate_setup') return { destination: null, sources: [] }
        return null
      },
      { shouldMockEvents: true },
    )
    const pinia = createPinia()
    const store = useRemovalStore(pinia)
    await store.review()
    await store.confirm()
    const wrapper = mount(RemovalScreen, { global: { plugins: [pinia] } })
    await flushPromises()

    expect(commands).toContainEqual(['removal_start', { token: 'abc' }])
    const text = wrapper.text()
    expect(text).toContain('Removal finished · 1 copy skipped')
    expect(text).toContain('clip.mp4 · access was denied')
    expect(text).toContain('extra copies you kept')

    await button(wrapper, 'Retry').trigger('click')
    await flushPromises()
    await button(wrapper, 'Retry all 1').trigger('click')
    await flushPromises()
    expect(commands).toContainEqual(['removal_retry', { ids: [7] }])
    expect(commands).toContainEqual(['removal_retry', { ids: null }])

    // While it runs there are Pause and Stop, and nothing to retry.
    view = { ...done, status: 'removing', done: 1, now: 'D:\\a\\clip.mp4', checking: true }
    await store.open()
    await flushPromises()
    expect(wrapper.text()).toContain('33% · Estimating time left…')
    expect(wrapper.text()).toContain('Now: D:\\a\\clip.mp4')
    expect(button(wrapper, 'Retry all 1')).toBeUndefined()
    await button(wrapper, 'Pause').trigger('click')
    await flushPromises()
    await button(wrapper, 'Stop').trigger('click')
    await flushPromises()
    expect(commands).toContainEqual(['removal_pause', { paused: true }])
    expect(commands.map(([command]) => command)).toContain('removal_stop')

    // A removal MStudio had to stop is not tried again.
    view = { ...done, status: 'failed', error: 'MStudio stopped' }
    await store.open()
    await flushPromises()
    expect(wrapper.get('[role=alert]').text()).toBe('MStudio stopped')
    expect(button(wrapper, 'Retry')).toBeUndefined()

    await button(wrapper, 'Check again').trigger('click')
    await flushPromises()
    expect(commands).toContainEqual(['migrate_start', { flow: 'duplicates' }])
    expect(commands.map(([command]) => command)).toContain('removal_close')
    wrapper.unmount()
  })
})
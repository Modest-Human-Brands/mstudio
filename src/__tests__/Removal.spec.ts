import { afterEach, describe, it, expect } from 'vite-plus/test'
import { flushPromises, mount } from '@vue/test-utils'
import { emit } from '@tauri-apps/api/event'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { createPinia } from 'pinia'

import CloseDuringRemoval from '../components/CloseDuringRemoval.vue'
import CopyCard from '../components/CopyCard.vue'
import RemovalConfirm from '../components/RemovalConfirm.vue'
import RemovalScreen from '../components/RemovalScreen.vue'
import type { Preview, Removal } from '../library/removal'
import { useRemovalStore } from '../stores/removal'

const preview: Preview = {
  token: 'abc',
  groups: 2,
  copies: 6,
  bytes: 6144,
  recycle: { files: 3, bytes: 3072, places: ['D:', 'E:'] },
  removable: { files: 1, bytes: 1024, places: ['F:'] },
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
  recycled: 2,
  recycledFiles: 2,
  recycledBytes: 2048,
  deleted: 1,
  deletedFiles: 1,
  deletedBytes: 1024,
  extraKept: 1,
  skippedCount: 1,
  skipped: [{ id: 7, name: 'clip.mp4', folder: 'D:\\a', reason: 'access was denied' }],
  recent: [],
  error: null,
  elapsed: 4000,
  lost: null,
  still: null,
  notReached: 0,
  restored: 0,
  renamed: 0,
}

const interrupted: Removal = {
  ...done,
  status: 'interrupted',
  done: 1,
  restored: 2,
  still: {
    copies: 2,
    recycle: { files: 1, bytes: 1024, places: ['D:'] },
    removable: { files: 0, bytes: 0, places: [] },
    network: { files: 1, bytes: 1024, places: ['\\\\nas\\media'] },
  },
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

    expect(text).toContain('Remove 6 extra copies (6.0 KB)?')
    expect(text).toContain('3 files on D: and E:')
    expect(text).toContain('Deleted permanently (no Recycle Bin)2 files on \\\\nas\\media')
    expect(text).toContain('USB and SD cards: may be deleted permanently1 file on F:')
    expect(text).toContain('Deleted files cannot be restored.')
    expect(text).toContain('Stay: offline or uncertain1 copy')
    // Enter must not remove anything by habit.
    expect(document.activeElement).toBe(wrapper.get('[role=dialog]').element)

    await button(wrapper, 'Remove copies').trigger('click')
    expect(wrapper.emitted('confirm')).toHaveLength(1)

    // With nothing that could be deleted, it does not speak of deleting.
    const none = { files: 0, bytes: 0, places: [] }
    await wrapper.setProps({ preview: { ...preview, removable: none, network: none } })
    expect(wrapper.text()).toContain('to the Recycle Bin?')
    expect(wrapper.text()).not.toContain('permanently')
    expect(wrapper.text()).not.toContain('cannot be restored')
    expect(button(wrapper, 'Move to Recycle Bin')).toBeDefined()

    await wrapper.setProps({ preview: { ...preview, copies: 0, removable: none, network: none } })
    expect(wrapper.text()).toContain('Nothing can be removed')
    expect(button(wrapper, 'Move to Recycle Bin').attributes('disabled')).toBeDefined()
    wrapper.unmount()
  })

  it('says on each copy to go whether it could be deleted permanently', () => {
    const note = (reach: string) =>
      mount(CopyCard, {
        props: {
          flow: 'duplicates',
          copy: { name: 'a.mp4', folder: 'Z:\\a', online: true, modified: 0, also: [], reach },
          place: 'Z:',
          folder: { own: 'Z:\\a', shared: '' },
          fate: 'remove',
          last: false,
          confirmed: true,
          inDestination: false,
        } as never,
      }).text()

    expect(note('local')).toContain('Goes to the Recycle Bin, if this drive has one')
    expect(note('removable')).toContain('deleted permanently if Windows can’t use a Recycle Bin')
    expect(note('network')).toContain('Deleted permanently · this share has no Recycle Bin')
  })

  it('waits to be resumed or ended after an interruption', async () => {
    const commands: string[] = []
    let view = interrupted
    mockIPC(
      (command) => {
        commands.push(command)
        return command === 'removal_view' ? view : null
      },
      { shouldMockEvents: true },
    )
    const pinia = createPinia()
    await useRemovalStore(pinia).open()
    const wrapper = mount(RemovalScreen, { global: { plugins: [pinia] } })
    await flushPromises()

    let text = wrapper.text()
    expect(text).toContain('Removal interrupted · 1 of 3 copies handled')
    expect(text).toContain('MStudio closed during the removal.')
    expect(text).toContain('2 files that were waiting to be deleted have their names back.')
    expect(text).toContain('Still to remove2 copies')
    expect(text).toContain('Deleted permanently (no Recycle Bin)1 file on \\\\nas\\media')
    expect(button(wrapper, 'Retry all 1')).toBeUndefined()
    expect(commands).not.toContain('removal_resume')

    await button(wrapper, 'Resume removal').trigger('click')
    await flushPromises()
    await button(wrapper, 'End removal').trigger('click')
    await flushPromises()
    expect(commands).toContain('removal_resume')
    expect(commands).toContain('removal_end')

    view = { ...interrupted, lost: '\\\\nas\\media', restored: 0, renamed: 1 }
    await useRemovalStore(pinia).open()
    await flushPromises()
    text = wrapper.text()
    expect(text).toContain('Removal paused · \\\\nas\\media stopped answering')
    expect(text).toContain('Reconnect the share, then resume.')
    expect(text).toContain('1 file is still waiting under its temporary name')

    view = { ...done, status: 'stopped', notReached: 2 }
    await useRemovalStore(pinia).open()
    await flushPromises()
    expect(wrapper.text()).toContain('Removal ended · 1 copy skipped')
    expect(wrapper.text()).toContain('not reached, copies stay2')
    wrapper.unmount()
  })

  it('asks before the window closes on a removal', async () => {
    const commands: string[] = []
    mockIPC((command) => void commands.push(command), { shouldMockEvents: true })
    const pinia = createPinia()
    const store = useRemovalStore(pinia)
    await store.open()
    await emit('removal://close-asked')
    expect(store.closeAsked).toBe(true)

    const wrapper = mount(CloseDuringRemoval, {
      global: { plugins: [pinia] },
      attachTo: document.body,
    })
    // Enter must not choose by habit.
    expect(document.activeElement).toBe(wrapper.get('[role=dialog]').element)
    await button(wrapper, 'Keep removing').trigger('click')
    expect(store.closeAsked).toBe(false)
    expect(commands).not.toContain('removal_quit')

    await button(wrapper, 'Finish copy and close').trigger('click')
    await flushPromises()
    expect(commands).toContain('removal_quit')
    expect(wrapper.text()).toContain('Finishing the copy, then closing…')
    expect(button(wrapper, 'Keep removing').attributes('disabled')).toBeDefined()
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
    expect(text).toContain('deleted permanently1')
    expect(text).toContain('Recycle Bin not counted1.0 KB')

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
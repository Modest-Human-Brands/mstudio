import { afterEach, describe, it, expect } from 'vite-plus/test'
import { flushPromises, mount } from '@vue/test-utils'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { createPinia } from 'pinia'

import App from '../App.vue'
import router from '../router'
import type { Snapshot } from '../library/api'

const commands: [string, unknown][] = []

async function render(snapshot: Snapshot) {
  commands.length = 0
  mockIPC(
    (command, args) => {
      commands.push([command, args])
      if (command === 'library_snapshot') return snapshot
      return command === 'library_locations' ? [] : null
    },
    { shouldMockEvents: true },
  )
  void router.push('/')
  await router.isReady()
  const wrapper = mount(App, { global: { plugins: [router, createPinia()] } })
  await flushPromises()
  return wrapper
}

describe('App', () => {
  afterEach(() => clearMocks())

  it('opens an empty library on the picker, which can be put off', async () => {
    const wrapper = await render({ sources: [], media: [], scanning: [], paused: false })

    expect(wrapper.text()).toContain('Choose what MStudio scans')
    const later = wrapper.findAll('button').find((button) => button.text() === 'Scan later')
    await later!.trigger('click')

    expect(wrapper.text()).toContain('Add your media')
    expect(wrapper.text()).toContain('No media yet')
  })

  it('shows sources, scan status and totals', async () => {
    const wrapper = await render({
      sources: [{ id: 1, path: 'D:\\Footage', scanned: false, count: 1 }],
      media: [
        {
          id: 1,
          name: 'a.jpg',
          kind: 'photo',
          size: 2048,
          width: 6000,
          height: 4000,
          version: 1,
          cloud: false,
        },
      ],
      scanning: [1],
      paused: false,
    })

    expect(wrapper.text()).toContain('Footage')
    expect(wrapper.text()).toContain('Scanning D:\\Footage')
    expect(wrapper.text()).toContain('1 item · 2.0 KB')

    const pause = wrapper.findAll('button').find((button) => button.text() === 'Pause')
    await pause!.trigger('click')
    await flushPromises()

    expect(commands).toContainEqual(['library_set_paused', { paused: true }])
    expect(wrapper.text()).toContain('Scan paused · D:\\Footage')
    expect(wrapper.text()).toContain('Resume')
  })
})
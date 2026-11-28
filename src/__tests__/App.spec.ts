import { afterEach, describe, it, expect } from 'vite-plus/test'
import { flushPromises, mount } from '@vue/test-utils'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { createPinia } from 'pinia'

import App from '../App.vue'
import router from '../router'
import type { Snapshot } from '../library/api'

async function render(snapshot: Snapshot) {
  mockIPC((command) => (command === 'library_snapshot' ? snapshot : null), {
    shouldMockEvents: true,
  })
  void router.push('/')
  await router.isReady()
  const wrapper = mount(App, { global: { plugins: [router, createPinia()] } })
  await flushPromises()
  return wrapper
}

describe('App', () => {
  afterEach(() => clearMocks())

  it('invites the user to add a folder when the library is empty', async () => {
    const wrapper = await render({ sources: [], media: [], scanning: [] })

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
    })

    expect(wrapper.text()).toContain('Footage')
    expect(wrapper.text()).toContain('Scanning D:\\Footage')
    expect(wrapper.text()).toContain('1 item · 2.0 KB')
  })
})
import { afterEach, describe, it, expect } from 'vite-plus/test'
import { flushPromises, mount } from '@vue/test-utils'
import { clearMocks, mockIPC, mockWindows } from '@tauri-apps/api/mocks'

import TitleBar from '../components/TitleBar.vue'

async function render(maximized: boolean) {
  const commands: string[] = []
  Object.assign(globalThis, { isTauri: true })
  mockWindows('main')
  mockIPC(
    (command) => {
      commands.push(command)
      return command === 'plugin:window|is_maximized' ? maximized : null
    },
    { shouldMockEvents: true },
  )
  const wrapper = mount(TitleBar, { props: { title: 'Library' } })
  await flushPromises()
  return { wrapper, commands }
}

describe('TitleBar', () => {
  afterEach(() => {
    clearMocks()
    Reflect.deleteProperty(globalThis, 'isTauri')
  })

  it('minimizes, maximizes and closes the window', async () => {
    const { wrapper, commands } = await render(false)

    for (const label of ['Minimize', 'Maximize', 'Close']) {
      await wrapper.get(`button[aria-label="${label}"]`).trigger('click')
    }
    await flushPromises()

    expect(commands).toEqual(
      expect.arrayContaining([
        'plugin:window|minimize',
        'plugin:window|toggle_maximize',
        'plugin:window|close',
      ]),
    )
  })

  it('offers to restore a maximized window', async () => {
    const { wrapper } = await render(true)

    expect(wrapper.find('button[aria-label="Restore"]').exists()).toBe(true)
  })

  it('lets the whole bar drag the window', async () => {
    const { wrapper } = await render(false)

    expect(wrapper.get('header').attributes('data-tauri-drag-region')).toBe('deep')
  })
})
import { afterEach, describe, it, expect } from 'vite-plus/test'
import { flushPromises, mount } from '@vue/test-utils'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { createPinia } from 'pinia'

import ScopePicker from '../components/ScopePicker.vue'
import type { Location } from '../library/api'

const location = (path: string, rest: Partial<Location> = {}): Location => ({
  id: `id:${path}`,
  path,
  name: path,
  group: 'internal',
  detail: 'Internal SSD · NTFS',
  removable: false,
  used: 1024 ** 3,
  added: false,
  available: true,
  inside: [],
  ...rest,
})

const drives = [
  location('C:\\'),
  location('F:\\', { group: 'external', removable: true, detail: 'Removable · exFAT' }),
]

async function render(mode: 'first' | 'edit', locations: Location[], fail?: string) {
  const scans: unknown[] = []
  let picked: Location | undefined
  mockIPC(
    (command, args) => {
      if (command === 'library_locations') return picked ? [...locations, picked] : locations
      if (command === 'library_pick_folder') {
        picked = location('C:\\Trips', {
          group: 'folder',
          detail: 'Chosen folder',
          used: null,
          inside: ['id:C:\\'],
        })
        return picked.path
      }
      if (command === 'library_scan') {
        if (fail) throw new Error(fail)
        scans.push(args)
      }
      if (command === 'library_snapshot') {
        return { sources: [], media: [], scanning: [], paused: false, preparing: null }
      }
      return null
    },
    { shouldMockEvents: true },
  )
  const wrapper = mount(ScopePicker, { props: { mode }, global: { plugins: [createPinia()] } })
  await flushPromises()
  const checked = () =>
    wrapper
      .findAll('label')
      .filter((row) => row.get('input').element.checked)
      .map((row) => row.attributes('title'))
  const click = async (text: string) => {
    await wrapper
      .findAll('button')
      .find((button) => button.text() === text)!
      .trigger('click')
    await flushPromises()
  }
  const toggle = (path: string) =>
    wrapper
      .findAll('label')
      .find((row) => row.attributes('title') === path)!
      .get('input')
      .trigger('change')
  return { wrapper, scans, checked, click, toggle }
}

describe('ScopePicker', () => {
  afterEach(() => clearMocks())

  it('groups drives and ticks only the internal ones at first', async () => {
    const { wrapper, checked, scans, click } = await render('first', drives)

    for (const title of ['Internal drives', 'External drives and cards', 'Folders']) {
      expect(wrapper.text()).toContain(title)
    }
    expect(wrapper.text()).toContain('No network drive is mapped')
    expect(checked()).toEqual(['C:\\'])
    expect(wrapper.text()).toContain('1 location selected · about 1.0 GB to scan')
    expect(scans).toEqual([])

    await click('Start scan')

    expect(scans).toEqual([{ ids: ['id:C:\\'] }])
  })

  it('cannot start with nothing ticked', async () => {
    const { wrapper, toggle } = await render('first', drives)

    await toggle('C:\\')

    const start = wrapper.findAll('button').find((button) => button.text() === 'Start scan')!
    expect(start.attributes('disabled')).toBeDefined()
  })

  it('ticks an added folder and says when a ticked drive already includes it', async () => {
    const { wrapper, checked, click } = await render('first', drives)

    await click('+ Add folder')

    expect(checked()).toEqual(['C:\\', 'C:\\Trips'])
    expect(wrapper.text()).toContain('Chosen folder · included in C:\\')
    expect(wrapper.text()).toContain('1 location selected')
  })

  it('shows what saving will remove from the library', async () => {
    const { wrapper, checked, toggle, click, scans } = await render('edit', [
      location('C:\\'),
      location('F:\\', { group: 'external', added: true }),
    ])
    expect(checked()).toEqual(['F:\\'])

    await toggle('F:\\')

    expect(wrapper.text()).toContain('Will be removed from the library: F:\\')
    await click('Save and rescan')
    expect(scans).toEqual([{ ids: [] }])
  })

  it('stays open and shows why a scan could not start', async () => {
    const { wrapper, click } = await render('first', drives, 'F: is no longer available')

    await click('Start scan')

    expect(wrapper.get('[role="alert"]').text()).toContain('F: is no longer available')
  })
})
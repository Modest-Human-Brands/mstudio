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
    expect(wrapper.text()).toContain('No server is added and no network drive is mapped.')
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

    await click('Add folder')

    expect(checked()).toEqual(['C:\\', 'C:\\Trips'])
    expect(wrapper.text()).toContain('Chosen folder · included in C:\\')
    expect(wrapper.text()).toContain('1 location selected')
  })

  it('connects to a server and ticks the shares added from it', async () => {
    const calls: [string, unknown][] = []
    const share = location('\\\\nas\\photos', {
      group: 'network',
      detail: 'Network share',
      used: null,
    })
    let added = false
    let refuse = true
    mockIPC((command, args) => {
      calls.push([command, args])
      if (command === 'library_locations') return added ? [...drives, share] : drives
      if (command === 'smb_discover') {
        return [{ name: 'Home NAS', host: 'nas.local', address: '192.168.1.10' }]
      }
      if (command === 'smb_connect') {
        if (refuse) throw 'nas.local did not accept that user name and password. (error 1326)'
        return { host: 'nas.local', shares: ['music', 'photos'] }
      }
      if (command === 'smb_add_shares') {
        added = true
        return [share.path]
      }
      return null
    })
    const wrapper = mount(ScopePicker, {
      props: { mode: 'edit' },
      global: { plugins: [createPinia()] },
      attachTo: document.body,
    })
    await flushPromises()
    const click = async (text: string) => {
      await wrapper
        .findAll('button')
        .find((button) => button.text().startsWith(text))!
        .trigger('click')
      await flushPromises()
    }
    const signIn = async () => {
      await wrapper.get('input[name="password"]').setValue('secret')
      await wrapper.get('[role=dialog] form').trigger('submit')
      await flushPromises()
    }

    await click('Connect to a server')
    await click('Home NAS')
    await wrapper.get('input[name="user"]').setValue('sam')
    await signIn()
    expect(wrapper.get('[role=alert]').text()).toContain('did not accept')

    refuse = false
    await signIn()
    await wrapper.findAll('[role=dialog] input')[1]!.trigger('change')
    await wrapper
      .findAll('[role=dialog] button')
      .find((button) => button.text() === 'Add')!
      .trigger('click')
    await flushPromises()

    expect(wrapper.find('[role=dialog]').exists()).toBe(false)
    expect(calls).toContainEqual([
      'smb_connect',
      { host: 'nas.local', user: 'sam', password: 'secret' },
    ])
    expect(calls).toContainEqual(['smb_add_shares', { host: 'nas.local', shares: ['photos'] }])
    const row = wrapper.findAll('label').find((label) => label.get('input').element.checked)
    expect(row?.attributes('title')).toBe(share.path)
    expect(wrapper.text()).toContain('1 location selected')
    wrapper.unmount()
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
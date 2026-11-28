import { afterEach, describe, it, expect } from 'vite-plus/test'
import { flushPromises, mount } from '@vue/test-utils'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { createPinia } from 'pinia'

import App from '../App.vue'
import MediaCard from '../components/MediaCard.vue'
import { useLibraryStore } from '../stores/library'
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

const footage = {
  id: 1,
  path: 'D:\\Footage',
  label: '',
  scanned: false,
  count: 1,
  online: true,
}

describe('App', () => {
  afterEach(() => clearMocks())

  it('opens an empty library on the picker, which can be put off', async () => {
    const wrapper = await render({
      sources: [],
      media: [],
      scanning: [],
      paused: false,
      preparing: null,
    })

    expect(wrapper.text()).toContain('Choose what MStudio scans')
    const later = wrapper.findAll('button').find((button) => button.text() === 'Scan later')
    await later!.trigger('click')

    expect(wrapper.text()).toContain('Add your media')
    expect(wrapper.text()).toContain('No media yet')
  })

  it('shows sources, scan status and totals', async () => {
    const wrapper = await render({
      sources: [footage],
      media: [
        {
          id: 1,
          source: 1,
          name: 'a.jpg',
          kind: 'photo',
          size: 2048,
          width: 6000,
          height: 4000,
          duration: null,
          qualities: [],
          incomplete: false,
          files: 1,
          version: 1,
          cloud: false,
        },
      ],
      scanning: [1],
      paused: false,
      preparing: null,
    })

    expect(wrapper.text()).toContain('Footage')
    expect(wrapper.text()).toContain('Scanning D:\\Footage')
    const footer = wrapper.get('footer').text()
    expect(footer).toContain('1 Media')
    expect(footer).toMatch(/1 Photo\s*2\.0 KB/)
    expect(footer).not.toContain('Video')

    const pause = wrapper.findAll('button').find((button) => button.text() === 'Pause')
    await pause!.trigger('click')
    await flushPromises()

    expect(commands).toContainEqual(['library_set_paused', { paused: true }])
    expect(wrapper.text()).toContain('Scan paused · D:\\Footage')
    expect(wrapper.text()).toContain('Resume')
  })

  it('dims the thumbnail of an offline item and labels it', () => {
    const media = {
      id: 1,
      source: 1,
      name: 'a.jpg',
      kind: 'photo' as const,
      size: 2048,
      width: 6000,
      height: 4000,
      duration: null,
      qualities: [],
      incomplete: false,
      files: 1,
      version: 1,
      cloud: false,
    }
    const card = mount(MediaCard, {
      props: { media, thumbHeight: 100, thumbnail: 'thumb.jpg', offline: true },
    })

    expect(card.text()).toContain('Offline')
    expect(card.get('img').classes()).toContain('opacity-40')
  })

  it('shows the length of a video', () => {
    const media = {
      id: 1,
      source: 1,
      name: 'a.mp4',
      kind: 'video' as const,
      size: 2048,
      width: 1920,
      height: 1080,
      duration: 151_400,
      qualities: [],
      incomplete: false,
      files: 1,
      version: 1,
      cloud: false,
    }

    const card = mount(MediaCard, { props: { media, thumbHeight: 100, thumbnail: 'thumb.jpg' } })

    expect(card.text()).toContain('2:31')
    expect(card.text()).toContain('1080p')
  })

  it('shows a stream as one card with its qualities and file count', () => {
    const media = {
      id: 1,
      source: 1,
      name: 'show',
      kind: 'stream' as const,
      size: 3 * 1024 * 1024,
      width: 1920,
      height: 1080,
      duration: 8_000,
      qualities: ['1080p', '720p', '480p'],
      incomplete: false,
      files: 1204,
      version: 1,
      cloud: false,
    }

    const card = mount(MediaCard, { props: { media, thumbHeight: 100, thumbnail: null } })

    expect(card.text()).toContain('1080p · 720p +1')
    expect(card.text()).toMatch(/3\.0 MB\s*· 1,204 files/)
    expect(card.attributes('title')).toContain('480p')

    const pieces = { ...media, qualities: [], incomplete: true }
    const rest = mount(MediaCard, { props: { media: pieces, thumbHeight: 100, thumbnail: null } })
    expect(rest.text()).toContain('Incomplete stream')
  })

  it('opens playable items in the viewer, and closes it with Escape', async () => {
    const item = {
      source: 1,
      width: null,
      height: null,
      duration: null,
      qualities: [],
      incomplete: false,
      files: 1,
      version: 1,
      cloud: false,
    }
    const photo = { ...item, id: 1, name: 'a.jpg', kind: 'photo' as const, size: 9 }
    const pieces = {
      ...item,
      id: 2,
      name: 'leftover',
      kind: 'stream' as const,
      size: 5,
      incomplete: true,
      files: 4,
    }
    const snapshot = {
      sources: [{ ...footage, scanned: true }],
      media: [photo, pieces],
      scanning: [],
      paused: false,
      preparing: null,
    }
    const pinia = createPinia()
    commands.length = 0
    mockIPC(
      (command, args) => {
        commands.push([command, args])
        if (command === 'library_snapshot') return snapshot
        if (command === 'library_open') {
          return { url: null, format: 'Stream pieces', folder: 'D:Footageleftover', modified: 0 }
        }
        return null
      },
      { shouldMockEvents: true },
    )
    void router.push('/')
    await router.isReady()
    const wrapper = mount(App, { global: { plugins: [router, pinia] }, attachTo: document.body })
    await flushPromises()

    const library = useLibraryStore(pinia)
    library.openViewer(photo.id)
    await flushPromises()
    expect(wrapper.find('[role=dialog]').exists()).toBe(false)

    library.openViewer(pieces.id)
    await flushPromises()
    const viewer = wrapper.get('[role=dialog]')
    expect(viewer.text()).toContain('1 / 1')
    expect(viewer.text()).toContain('its playlist is missing')
    expect(viewer.text()).toContain('4 pieces in D:Footageleftover')
    expect(commands).toContainEqual(['library_open', { id: 2 }])

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    await flushPromises()
    expect(wrapper.find('[role=dialog]').exists()).toBe(false)
    expect(commands).toContainEqual(['library_close', {}])
    wrapper.unmount()
  })

  it('lets a card be opened only when it can be played', async () => {
    const media = {
      id: 1,
      source: 1,
      name: 'a.mp3',
      kind: 'audio' as const,
      size: 2048,
      width: null,
      height: null,
      duration: 1000,
      qualities: [],
      incomplete: false,
      files: 1,
      version: 1,
      cloud: false,
    }
    const audio = mount(MediaCard, { props: { media, thumbHeight: 100, thumbnail: null } })
    await audio.get('[role=button]').trigger('keydown.enter')
    await audio.get('[role=button]').trigger('click')
    expect(audio.emitted('open')).toHaveLength(2)

    const photo = mount(MediaCard, {
      props: { media: { ...media, kind: 'photo' as const }, thumbHeight: 100, thumbnail: null },
    })
    expect(photo.find('[role=button]').exists()).toBe(false)
    await photo.trigger('click')
    expect(photo.emitted('open')).toBeUndefined()
  })

  it('asks for the password again when a server refuses it', async () => {
    const wrapper = await render({
      sources: [
        {
          ...footage,
          path: '\\\\nas\\photos',
          scanned: true,
          online: false,
          signIn: { host: 'nas', user: 'sam' },
        },
      ],
      media: [],
      scanning: [],
      paused: false,
      preparing: null,
    })

    await wrapper
      .findAll('button')
      .find((button) => button.text() === 'Sign in')!
      .trigger('click')
    const dialog = wrapper.get('[role=dialog]')
    expect(dialog.text()).toContain('nas needs you to sign in again.')
    expect(dialog.get<HTMLInputElement>('input[name="user"]').element.value).toBe('sam')
    expect(commands.map(([name]) => name)).not.toContain('smb_discover')

    await dialog.get('input[name="password"]').setValue('new one')
    await dialog.get('form').trigger('submit')
    await flushPromises()

    expect(commands).toContainEqual([
      'smb_connect',
      { host: 'nas', user: 'sam', password: 'new one' },
    ])
    expect(wrapper.find('[role=dialog]').exists()).toBe(false)
  })

  it('keeps the items of a disconnected drive, marked offline', async () => {
    const wrapper = await render({
      sources: [
        { ...footage, path: 'F:\\', label: 'CARD (F:)', scanned: true, online: false },
        { ...footage, id: 2, scanned: true },
      ],
      media: [
        {
          id: 1,
          source: 1,
          name: 'a.jpg',
          kind: 'photo',
          size: 2048,
          width: 6000,
          height: 4000,
          duration: null,
          qualities: [],
          incomplete: false,
          files: 1,
          version: 1,
          cloud: false,
        },
      ],
      scanning: [],
      paused: false,
      preparing: { sourceId: 2, done: 3, total: 8 },
    })

    expect(wrapper.text()).toContain('CARD (F:) is offline · 1 item is unavailable')
    expect(wrapper.text()).toContain('1 Media')
    expect(wrapper.text()).toMatch(/Preparing thumbnails for\s+Footage\s*· 3 of\s+8/)

    const click = async (text: string) => {
      await wrapper
        .findAll('button')
        .find((button) => button.text() === text)!
        .trigger('click')
      await flushPromises()
    }
    await click('Retry')
    await click('Rescan')
    await wrapper.get('[aria-label="Rescan all"]').trigger('click')
    await flushPromises()

    expect(commands.filter(([name]) => /^library_(rescan|check)/.test(name))).toEqual([
      ['library_check_sources', {}],
      ['library_rescan', { id: 2 }],
      ['library_rescan', { id: null }],
    ])
  })
})
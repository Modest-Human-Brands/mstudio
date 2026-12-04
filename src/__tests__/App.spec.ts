import { afterEach, describe, it, expect } from 'vite-plus/test'
import { flushPromises, mount } from '@vue/test-utils'
import { clearMocks, mockConvertFileSrc, mockIPC } from '@tauri-apps/api/mocks'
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
          date: 0,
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
      date: 0,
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
      date: 0,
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
      date: 0,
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

  it('opens items in the viewer, and closes it with Escape', async () => {
    const item = {
      source: 1,
      width: null,
      height: null,
      duration: null,
      qualities: [],
      incomplete: false,
      files: 1,
      version: 1,
      date: 0,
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
    library.openViewer(pieces.id)
    await flushPromises()
    const viewer = wrapper.get('[role=dialog]')
    expect(viewer.text()).toContain('2 / 2')
    expect(viewer.text()).toContain('its playlist is missing')
    expect(viewer.text()).toContain('4 pieces in D:Footageleftover')
    expect(commands).toContainEqual(['library_open', { id: 2 }])

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    await flushPromises()
    expect(wrapper.find('[role=dialog]').exists()).toBe(false)
    expect(commands).toContainEqual(['library_close', {}])
    wrapper.unmount()
  })

  it('lets every card be opened', async () => {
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
      date: 0,
      cloud: false,
    }
    const audio = mount(MediaCard, { props: { media, thumbHeight: 100, thumbnail: null } })
    await audio.get('[role=button]').trigger('keydown.enter')
    await audio.get('[role=button]').trigger('click')
    expect(audio.emitted('open')).toHaveLength(2)

    const photo = mount(MediaCard, {
      props: { media: { ...media, kind: 'photo' as const }, thumbHeight: 100, thumbnail: null },
    })
    await photo.get('[role=button]').trigger('click')
    expect(photo.emitted('open')).toHaveLength(1)
  })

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
  const snapshot = {
    sources: [{ ...footage, scanned: true }],
    media: [
      { ...item, id: 1, name: 'beach10.jpg', kind: 'photo' as const, size: 30, date: 1 },
      { ...item, id: 2, name: 'beach2.jpg', kind: 'photo' as const, size: 20, date: 3 },
      { ...item, id: 3, name: 'show', kind: 'stream' as const, size: 10, date: 2 },
    ],
    scanning: [],
    paused: false,
    preparing: null,
  }

  async function renderLibrary(open: () => unknown = () => null) {
    mockConvertFileSrc('windows')
    commands.length = 0
    mockIPC(
      (command, args) => {
        commands.push([command, args])
        if (command === 'library_snapshot') return snapshot
        return command === 'library_open' ? open() : null
      },
      { shouldMockEvents: true },
    )
    const pinia = createPinia()
    void router.push('/')
    await router.isReady()
    const wrapper = mount(App, { global: { plugins: [router, pinia] }, attachTo: document.body })
    await flushPromises()
    return { wrapper, library: useLibraryStore(pinia) }
  }

  it('searches, filters and sorts the library, and says when nothing matches', async () => {
    const { wrapper, library } = await renderLibrary()
    const names = () => library.shown.map((media) => media.name)
    const press = async (text: string) => {
      await wrapper
        .findAll('button')
        .find((button) => button.text() === text)!
        .trigger('click')
    }

    expect(names()).toEqual(['beach10.jpg', 'beach2.jpg', 'show'])
    await press('Sort: Size')
    await press('Date · newest first')
    expect(names()).toEqual(['beach2.jpg', 'show', 'beach10.jpg'])
    await press('Sort: Date')
    await press('Name · A to Z')
    expect(names()).toEqual(['beach2.jpg', 'beach10.jpg', 'show'])

    await press('Videos')
    expect(names()).toEqual(['show'])
    expect(wrapper.text()).toMatch(/1 of\s+3 items/)

    await press('Audio')
    expect(wrapper.text()).toContain('No audio in your library.')
    await press('Clear filter')

    const search = wrapper.get('input[aria-label="Search media"]')
    await search.setValue('JPG beach1')
    expect(names()).toEqual(['beach10.jpg'])
    await search.setValue('sunset')
    expect(wrapper.text()).toContain('No media matches “sunset”.')
    await press('Clear search and filter')
    expect(names()).toHaveLength(3)
    wrapper.unmount()
  })

  it('opens a category from the sidebar, and greys out what is not built', async () => {
    const { wrapper, library } = await renderLibrary()
    const entry = (title: string) =>
      wrapper.findAll('nav button').find((button) => button.attributes('title')?.startsWith(title))!

    for (const title of ['Sequel', 'Series', 'Documents', 'Your tags']) {
      expect(entry(title).attributes()).toHaveProperty('disabled')
      expect(entry(title).text()).toContain('Not yet')
    }
    library.typeFilter = 'photo'
    await entry('Videos').trigger('click')
    expect(library.shown.map((media) => media.name)).toEqual(['show'])
    expect(entry('Videos').attributes('aria-current')).toBe('page')
    expect(entry('Library').attributes('aria-current')).toBeUndefined()
    expect(wrapper.find('[aria-label="Type"]').exists()).toBe(false)
    expect(wrapper.get('input[aria-label="Search media"]').attributes('placeholder')).toBe(
      'Search videos',
    )
    expect(wrapper.text()).toMatch(/1 video ·/)

    await entry('Music').trigger('click')
    expect(wrapper.text()).toContain('No tracks in your library.')
    await wrapper
      .findAll('button')
      .find((button) => button.text() === 'Show all media')!
      .trigger('click')
    expect(library.category).toBeNull()
    expect(library.shown).toHaveLength(3)
    wrapper.unmount()
  })

  it('steps through what the grid shows, and opens a file outside the app', async () => {
    const { wrapper, library } = await renderLibrary(() => ({
      url: 'item/a.jpg',
      format: 'JPG',
      folder: 'D:\\Footage',
      modified: 0,
    }))
    library.sortBy = 'name'
    library.query = 'beach'
    library.openViewer(2)
    await flushPromises()
    const viewer = wrapper.get('[role=dialog]')
    expect(viewer.text()).toContain('1 / 2')

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight' }))
    await flushPromises()
    expect(library.viewing?.name).toBe('beach10.jpg')

    // A photo the webview cannot draw is offered to another app.
    await viewer.get('img[alt="beach10.jpg"]').trigger('error')
    expect(viewer.text()).toContain('This photo can’t be shown here.')

    for (const text of ['Show in folder', 'Open in default app']) {
      await viewer
        .findAll('button')
        .find((button) => button.text() === text)!
        .trigger('click')
    }
    await flushPromises()
    expect(commands).toContainEqual(['library_reveal', { id: 1 }])
    expect(commands).toContainEqual(['library_open_outside', { id: 1 }])
    wrapper.unmount()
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
          date: 0,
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

  it('tests the path to a source, and removes one only after asking', async () => {
    commands.length = 0
    const sources = [
      { ...footage, scanned: true },
      { ...footage, id: 2, path: 'E:\\Archive', scanned: true, online: false },
    ]
    let tested = false
    mockIPC(
      (command, args) => {
        commands.push([command, args])
        const test = { latencyMs: 0.24, bytesPerSecond: 480 * 1024 * 1024, at: Date.now() }
        if (command === 'library_snapshot') {
          return { sources, media: [], scanning: [], paused: false, preparing: null }
        }
        if (command === 'connections_view') {
          return [
            { id: 1, kind: 'folder', scannedAt: null, test: tested ? test : null },
            { id: 2, kind: 'usb', scannedAt: null, test: null },
          ]
        }
        if (command === 'connections_test') {
          tested = true
          return test
        }
        return command === 'library_locations' ? [] : null
      },
      { shouldMockEvents: true },
    )
    void router.push('/')
    await router.isReady()
    const wrapper = mount(App, { global: { plugins: [router, createPinia()] } })
    await flushPromises()
    const click = async (text: string) => {
      await wrapper
        .findAll('button')
        .find((button) => button.text() === text)!
        .trigger('click')
      await flushPromises()
    }

    await wrapper.get('nav button[title="Connections"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Local folder')
    expect(wrapper.text()).toContain('Offline · no path')
    expect(wrapper.text()).toContain('Not tested')

    // Only sources that can be reached are tested.
    await click('Test all')
    expect(commands.filter(([name]) => name === 'connections_test')).toEqual([
      ['connections_test', { id: 1 }],
    ])
    expect(wrapper.text()).toContain('480 MB/s')
    expect(wrapper.text()).toContain('0.2 ms')

    await wrapper.get('button[title="E:\\\\Archive"]').trigger('click')
    expect(wrapper.get('aside').text()).toContain('This drive is not connected.')
    await click('Retry')
    expect(commands).toContainEqual(['library_check_sources', {}])

    await click('Remove from library')
    expect(wrapper.get('aside').text()).toContain('Your files stay where they are.')
    expect(commands.some(([name]) => name === 'library_remove_source')).toBe(false)
    // The sidebar has Remove buttons of its own.
    const panel = wrapper.get('aside').findAll('button')
    await panel.find((button) => button.text() === 'Remove')!.trigger('click')
    await flushPromises()
    expect(commands).toContainEqual(['library_remove_source', { id: 2 }])
    expect(wrapper.find('aside').exists()).toBe(false)
    wrapper.unmount()
  })
  it('shows each source above the library, and remembers the thumbnail size', async () => {
    localStorage.clear()
    mockIPC(
      (command) => {
        if (command === 'library_snapshot') {
          return {
            sources: [
              { ...footage, scanned: true },
              { ...footage, id: 2, path: 'E:\\Archive', scanned: true, online: false },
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
                date: 0,
                cloud: false,
              },
            ],
            scanning: [],
            paused: false,
            preparing: null,
          }
        }
        if (command === 'connections_view') {
          const test = { latencyMs: 0.24, bytesPerSecond: 480 * 1024 * 1024, at: 0 }
          return [{ id: 1, kind: 'folder', scannedAt: null, test }]
        }
        return command === 'library_locations' ? [] : null
      },
      { shouldMockEvents: true },
    )
    const pinia = createPinia()
    void router.push('/')
    await router.isReady()
    const wrapper = mount(App, { global: { plugins: [router, pinia] } })
    await flushPromises()

    const strip = wrapper.get('section[aria-label="Connections"]')
    expect(strip.text()).toContain('480 MB/s · 0.2 ms')
    expect(strip.get('button[title="E:\\\\Archive"]').text()).toContain('Offline')

    await wrapper.get('footer input[type="range"]').setValue('4')
    await flushPromises()
    expect(localStorage.getItem('mstudio.thumbnail-size')).toBe('4')

    // A chip opens Connections with its source chosen.
    await strip.get('button[title="E:\\\\Archive"]').trigger('click')
    await flushPromises()
    expect(wrapper.get('aside').text()).toContain('E:\\Archive')
    wrapper.unmount()
    localStorage.clear()
  })
})
import { computed, ref, shallowReactive, shallowRef } from 'vue'
import { defineStore } from 'pinia'

import * as api from '@/library/api'
import { createThumbnailQueue } from '@/library/thumbnailQueue'

/**
 * How long to wait before reloading the list during a scan. Large lists take
 * longer to load, so they are reloaded less often.
 */
const refreshDelay = (items: number) => Math.max(2500, items / 10)

export const useLibraryStore = defineStore('library', () => {
  const sources = shallowRef<api.Source[]>([])
  const media = shallowRef<api.Media[]>([])
  const scanning = ref<number[]>([])
  const found = ref(0)
  const paused = ref(false)
  /** The source picker, opened over a library that already has sources. */
  const pickerOpen = ref(false)
  /** The user chose "Scan later" on the first screen. */
  const scanLater = ref(false)
  const notice = ref<string | null>(null)
  const loaded = ref(false)

  const totalBytes = computed(() => media.value.reduce((sum, item) => sum + item.size, 0))
  const activeSource = computed(() =>
    sources.value.find((source) => source.id === scanning.value[0]),
  )

  const thumbnails = shallowReactive(new Map<string, string | null>())
  const queue = createThumbnailQueue(api.getThumbnail, thumbnails)

  let latest = 0
  let timer: ReturnType<typeof setTimeout> | undefined

  async function refresh() {
    clearTimeout(timer)
    timer = undefined
    const request = ++latest
    const snapshot = await api.getSnapshot()
    // An older reply must not replace a newer one.
    if (request !== latest) return
    sources.value = snapshot.sources
    media.value = snapshot.media
    scanning.value = snapshot.scanning
    paused.value = snapshot.paused
    loaded.value = true
  }

  function report(error: unknown) {
    notice.value = String(error)
  }

  function handleScan(event: api.ScanEvent) {
    found.value = event.done ? 0 : event.found
    if (event.error) notice.value = event.error
    else if (event.done && event.skipped > 0) {
      notice.value = `Scan finished, but ${event.skipped} folders or files could not be read.`
    }
    if (event.done) refresh().catch(report)
    else timer ??= setTimeout(() => refresh().catch(report), refreshDelay(media.value.length))
  }

  let started = false
  async function start() {
    if (started) return
    started = true
    try {
      // Listen before the first load so no event is missed.
      await api.onScan(handleScan)
      await refresh()
    } catch (error) {
      report(error)
    }
  }

  /** Errors are left to the source picker, which stays open to show them. */
  async function startScan(paths: string[]) {
    notice.value = null
    await api.startScan(paths)
    pickerOpen.value = false
    scanLater.value = false
    await refresh().catch(report)
  }

  async function setPaused(value: boolean) {
    try {
      await api.setPaused(value)
      paused.value = value
    } catch (error) {
      report(error)
    }
  }

  async function removeSource(id: number) {
    notice.value = null
    try {
      await api.removeSource(id)
      await refresh()
    } catch (error) {
      report(error)
    }
  }

  return {
    sources,
    media,
    scanning,
    found,
    paused,
    pickerOpen,
    scanLater,
    notice,
    loaded,
    totalBytes,
    activeSource,
    thumbnails,
    wantThumbnails: (items: api.Media[]) => queue.want(items),
    start,
    startScan,
    setPaused,
    removeSource,
  }
})
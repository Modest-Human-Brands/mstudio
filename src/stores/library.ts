import { computed, ref, shallowReactive, shallowRef } from 'vue'
import { defineStore } from 'pinia'
import { useTimeoutFn } from '@vueuse/core'

import * as api from '@/library/api'
import { createThumbnailQueue } from '@/library/thumbnailQueue'
import { totals } from '@/library/totals'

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
  const preparing = ref<api.Preparing | null>(null)
  /** The source picker, opened over a library that already has sources. */
  const pickerOpen = ref(false)
  /** The user chose "Scan later" on the first screen. */
  const scanLater = ref(false)
  const notice = ref<string | null>(null)
  const loaded = ref(false)

  const byType = computed(() => totals(media.value))
  const activeSource = computed(() =>
    sources.value.find((source) => source.id === scanning.value[0]),
  )

  const offline = computed(() => sources.value.filter((source) => !source.online))
  const offlineIds = computed(() => new Set(offline.value.map((source) => source.id)))
  const unavailable = computed(() => offline.value.reduce((sum, source) => sum + source.count, 0))
  const preparingSource = computed(() =>
    sources.value.find((source) => source.id === preparing.value?.sourceId),
  )

  const thumbnails = shallowReactive(new Map<string, string | null>())
  const queue = createThumbnailQueue(api.getThumbnail, thumbnails)

  let latest = 0
  /** A reload waiting to happen while a scan adds files. */
  const reload = useTimeoutFn(
    () => refresh().catch(report),
    () => refreshDelay(media.value.length),
    { immediate: false },
  )

  async function refresh() {
    reload.stop()
    const request = ++latest
    const snapshot = await api.getSnapshot()
    // An older reply must not replace a newer one.
    if (request !== latest) return
    sources.value = snapshot.sources
    media.value = snapshot.media
    scanning.value = snapshot.scanning
    paused.value = snapshot.paused
    preparing.value = snapshot.preparing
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
    else if (!reload.isPending.value) reload.start()
  }

  /** A reconnected drive can now provide thumbnails it could not before. */
  function handleSources() {
    for (const [key, url] of thumbnails) if (url === null) thumbnails.delete(key)
    refresh().catch(report)
  }

  let started = false
  async function start() {
    if (started) return
    started = true
    try {
      // Listen before the first load so no event is missed.
      await api.onScan(handleScan)
      await api.onSources(handleSources)
      await api.onPreparing((value) => (preparing.value = value))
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

  async function rescan(id: number | null) {
    notice.value = null
    try {
      await api.rescan(id)
      await refresh()
    } catch (error) {
      report(error)
    }
  }

  async function checkSources() {
    try {
      await api.checkSources()
      await refresh()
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
    preparing,
    preparingSource,
    offline,
    offlineIds,
    unavailable,
    pickerOpen,
    scanLater,
    notice,
    loaded,
    totals: byType,
    activeSource,
    thumbnails,
    // Sound files have no picture.
    wantThumbnails: (items: api.Media[]) => queue.want(items.filter((m) => m.kind !== 'audio')),
    start,
    startScan,
    setPaused,
    rescan,
    checkSources,
    removeSource,
  }
})
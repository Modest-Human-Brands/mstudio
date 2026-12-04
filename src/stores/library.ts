import { computed, ref, shallowReactive, shallowRef } from 'vue'
import { defineStore } from 'pinia'
import { useLocalStorage, useTimeoutFn } from '@vueuse/core'

import * as api from '@/library/api'
import { DEFAULT_SIZE, SIZES } from '@/library/masonry'
import { describeScan } from '@/library/scanReport'
import { createThumbnailQueue } from '@/library/thumbnailQueue'
import { totals } from '@/library/totals'
import { filterMedia, sortMedia, type Category, type SortBy, type TypeFilter } from '@/library/view'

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
  /** What fills the space beside the sidebar. */
  const screen = ref<'library' | 'connections' | 'duplicates' | 'migration'>('library')
  /** The source picker, opened over a library that already has sources. */
  const pickerOpen = ref(false)
  /** The user chose "Scan later" on the first screen. */
  const scanLater = ref(false)
  const notice = ref<string | null>(null)
  /** Reports of finished scans, until the user dismisses them. */
  const scanReports = ref<string[]>([])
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

  /** The thumbnail size slider's position, kept for next time. */
  const savedSize = useLocalStorage('mstudio.thumbnail-size', DEFAULT_SIZE)
  const thumbSize = computed({
    // What was saved may be from another version, or damaged.
    get: () => (SIZES[savedSize.value] ? savedSize.value : DEFAULT_SIZE),
    set: (value: number) => (savedSize.value = value),
  })

  const query = ref('')
  const typeFilter = ref<TypeFilter>('all')
  const sortBy = ref<SortBy>('size')
  /** The category chosen in the sidebar, or none for the whole library. */
  const category = ref<Category | null>(null)
  const sorted = computed(() => sortMedia(media.value, sortBy.value))
  /** What the grid shows, in its order. The viewer steps through the same. */
  const shown = computed(() =>
    filterMedia(sorted.value, query.value, category.value ?? typeFilter.value),
  )
  /** Whether a search or filter narrows the screen that is open. */
  const filtering = computed(
    () => !!query.value.trim() || (!category.value && typeFilter.value !== 'all'),
  )

  /** Opens the whole library, or one category of it. */
  function browse(next: Category | null) {
    screen.value = 'library'
    if (category.value === next) return
    category.value = next
    clearFilters()
  }

  function clearFilters() {
    query.value = ''
    typeFilter.value = 'all'
  }

  const viewingId = ref<number | null>(null)
  /** The item in the viewer. It closes if a scan removes the item. */
  const viewing = computed(() => shown.value.find((item) => item.id === viewingId.value))

  function openViewer(id: number) {
    viewingId.value = id
  }

  function closeViewer() {
    viewingId.value = null
  }

  /** Moves to the item before (-1) or after (1) the one shown. */
  function step(by: number) {
    const at = shown.value.findIndex((item) => item.id === viewingId.value)
    const next = at < 0 ? undefined : shown.value[at + by]
    if (next) viewingId.value = next.id
  }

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
    const source = sources.value.find((item) => item.id === event.sourceId)
    if (event.times) {
      scanReports.value.push(describeScan(source?.path ?? 'Source', event.found, event.times))
    }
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
    screen,
    pickerOpen,
    scanLater,
    notice,
    scanReports,
    loaded,
    totals: byType,
    query,
    typeFilter,
    category,
    browse,
    sortBy,
    thumbSize,
    shown,
    filtering,
    clearFilters,
    viewing,
    openViewer,
    closeViewer,
    step,
    activeSource,
    thumbnails,
    // Sound files have no picture.
    wantThumbnails: (items: api.Media[]) => queue.want(items.filter((m) => m.kind !== 'audio')),
    start,
    refresh: () => refresh().catch(report),
    startScan,
    setPaused,
    rescan,
    checkSources,
    removeSource,
  }
})
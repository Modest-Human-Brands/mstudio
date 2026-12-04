<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'

import ConnectionStrip from '@/components/ConnectionStrip.vue'
import ConnectionsView from '@/components/ConnectionsView.vue'
import DuplicatesView from '@/components/DuplicatesView.vue'
import EmptyLibrary from '@/components/EmptyLibrary.vue'
import LibrarySidebar from '@/components/LibrarySidebar.vue'
import LibraryToolbar from '@/components/LibraryToolbar.vue'
import LibraryTotals from '@/components/LibraryTotals.vue'
import MediaGrid from '@/components/MediaGrid.vue'
import MediaViewer from '@/components/MediaViewer.vue'
import MigrationView from '@/components/MigrationView.vue'
import NoResults from '@/components/NoResults.vue'
import ScanReports from '@/components/ScanReports.vue'
import ScopePicker from '@/components/ScopePicker.vue'
import ThumbnailSize from '@/components/ThumbnailSize.vue'
import { formatBytes, formatCount, sourceName } from '@/library/format'
import { CATEGORIES } from '@/library/view'
import { useLibraryStore } from '@/stores/library'

const library = useLibraryStore()
onMounted(() => library.start())

const offlineMessage = computed(() => {
  const [first, ...rest] = library.offline
  if (!first) return null
  const what = rest.length ? `${rest.length + 1} sources are` : `${sourceName(first)} is`
  const items = library.unavailable === 1 ? 'item is' : 'items are'
  return `${what} offline · ${formatCount(library.unavailable)} ${items} unavailable`
})

/** The open category, with how much it holds. */
const section = computed(() => {
  const kind = library.category
  return kind ? { ...CATEGORIES[kind], ...library.totals[kind] } : null
})

const retrying = ref(false)

async function retry() {
  retrying.value = true
  await library.checkSources()
  retrying.value = false
}
</script>

<template>
  <main
    v-if="library.loaded && !library.sources.length && !library.scanLater"
    class="flex justify-center p-8"
  >
    <ScopePicker mode="first" class="w-160" @cancel="library.scanLater = true" />
  </main>

  <div v-else class="relative flex">
    <LibrarySidebar />

    <ConnectionsView
      v-if="library.screen === 'connections' && library.sources.length"
      class="min-w-0 grow"
    />
    <DuplicatesView
      v-else-if="library.screen === 'duplicates' && library.sources.length"
      class="min-w-0 grow"
    />
    <MigrationView
      v-else-if="library.screen === 'migration' && library.sources.length"
      class="min-w-0 grow"
    />

    <main v-else class="flex min-w-0 grow flex-col">
      <LibraryToolbar v-if="library.media.length" />
      <ConnectionStrip v-if="library.sources.length" class="shrink-0" />
      <div
        v-if="library.activeSource"
        class="mx-3 mt-3 flex items-center gap-3 rounded-lg border border-accent bg-accent/25 py-1.5 pr-1.5 pl-4 text-title"
      >
        <!-- Only a long path is shortened; the counts always show. -->
        <p role="status" class="flex min-w-0 grow gap-1 whitespace-nowrap">
          <span class="truncate"
            >{{ library.paused ? 'Scan paused ·' : 'Scanning' }}
            {{ library.activeSource.path }}</span
          >
          <span v-if="library.found" class="shrink-0">
            · {{ formatCount(library.found) }} files found
          </span>
          <span v-if="library.scanning.length > 1" class="shrink-0">
            · {{ library.scanning.length - 1 }} more waiting
          </span>
        </p>
        <button
          type="button"
          class="shrink-0 cursor-pointer rounded-lg px-4 py-1.5 font-medium hover:bg-field"
          @click="library.setPaused(!library.paused)"
        >
          {{ library.paused ? 'Resume' : 'Pause' }}
        </button>
      </div>
      <div
        v-else-if="library.preparing && library.preparingSource"
        class="mx-3 mt-3 flex items-center gap-3 rounded-lg border border-line py-1.5 pr-1.5 pl-4"
      >
        <p class="flex min-w-0 grow gap-1 whitespace-nowrap">
          <span class="truncate">
            {{ library.paused ? 'Thumbnails paused ·' : 'Preparing thumbnails for' }}
            {{ sourceName(library.preparingSource) }}
          </span>
          <span class="shrink-0">
            · {{ formatCount(library.preparing.done) }} of
            {{ formatCount(library.preparing.total) }}
          </span>
        </p>
        <button
          type="button"
          class="shrink-0 cursor-pointer rounded-lg px-4 py-1.5 font-medium hover:bg-field"
          @click="library.setPaused(!library.paused)"
        >
          {{ library.paused ? 'Resume' : 'Pause' }}
        </button>
      </div>
      <div
        v-if="offlineMessage"
        class="mx-3 mt-3 flex items-center gap-3 rounded-lg border border-error py-1.5 pr-1.5 pl-4"
      >
        <span class="size-2 shrink-0 rounded-full bg-error" />
        <p class="min-w-0 grow truncate font-medium text-title">{{ offlineMessage }}</p>
        <button
          type="button"
          class="shrink-0 cursor-pointer rounded-lg bg-raised px-4 py-1.5 font-medium text-title hover:bg-field disabled:cursor-default"
          :disabled="retrying"
          @click="retry"
        >
          {{ retrying ? 'Checking…' : 'Retry' }}
        </button>
      </div>
      <div
        v-if="library.notice"
        role="alert"
        class="mx-3 mt-3 flex items-center gap-3 rounded-lg border border-error px-4 py-2"
      >
        <span class="min-w-0 grow break-words">{{ library.notice }}</span>
        <button type="button" class="cursor-pointer text-muted" @click="library.notice = null">
          Dismiss
        </button>
      </div>

      <ScanReports v-if="library.scanReports.length" class="mx-3 mt-3" />

      <EmptyLibrary
        v-if="library.loaded && !library.sources.length"
        class="grow"
        @choose="library.scanLater = false"
      />
      <p
        v-else-if="library.loaded && !library.media.length"
        class="flex grow items-center justify-center text-muted"
      >
        <template v-if="!library.activeSource">No media found.</template>
        <template v-else-if="library.paused">Scanning is paused.</template>
        <template v-else>Looking for media…</template>
      </p>
      <NoResults v-else-if="library.media.length && !library.shown.length" class="grow" />
      <MediaGrid v-else class="min-h-0 grow" />

      <footer class="flex h-9 shrink-0 items-center gap-4 px-4 text-xs text-muted">
        <span v-if="library.filtering && library.media.length" role="status">
          {{ formatCount(library.shown.length) }} of
          {{ formatCount(section ? section.count : library.media.length) }}
          {{ section ? section.items : 'items' }}
        </span>
        <span v-else-if="section && library.media.length">
          {{ formatCount(section.count) }} {{ section.count === 1 ? section.one : section.items }} ·
          {{ formatBytes(section.size) }}
        </span>
        <LibraryTotals v-else-if="library.media.length" />
        <span v-else-if="library.loaded">No media yet</span>
        <ThumbnailSize v-if="library.shown.length" class="ml-auto shrink-0" />
      </footer>
    </main>

    <MediaViewer v-if="library.viewing" class="absolute inset-0 z-20" />

    <div
      v-if="library.pickerOpen"
      class="absolute inset-0 z-10 flex items-center justify-center bg-black/60 p-6"
    >
      <ScopePicker
        mode="edit"
        role="dialog"
        aria-modal="true"
        aria-label="Choose what MStudio scans"
        class="max-h-full w-172 rounded-2xl border border-line bg-raised p-6"
        @cancel="library.pickerOpen = false"
      />
    </div>
  </div>
</template>
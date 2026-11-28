<script setup lang="ts">
import { onMounted } from 'vue'

import EmptyLibrary from '@/components/EmptyLibrary.vue'
import LibrarySidebar from '@/components/LibrarySidebar.vue'
import MediaGrid from '@/components/MediaGrid.vue'
import ScopePicker from '@/components/ScopePicker.vue'
import { formatBytes, formatCount } from '@/library/format'
import { useLibraryStore } from '@/stores/library'

const library = useLibraryStore()
onMounted(() => library.start())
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

    <main class="flex min-w-0 grow flex-col">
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
        v-if="library.notice"
        role="alert"
        class="mx-3 mt-3 flex items-center gap-3 rounded-lg border border-error px-4 py-2"
      >
        <span class="min-w-0 grow break-words">{{ library.notice }}</span>
        <button type="button" class="cursor-pointer text-muted" @click="library.notice = null">
          Dismiss
        </button>
      </div>

      <EmptyLibrary
        v-if="library.loaded && !library.sources.length"
        class="grow"
        @choose="library.scanLater = false"
      />
      <p
        v-else-if="library.loaded && !library.media.length"
        class="flex grow items-center justify-center text-muted"
      >
        <template v-if="!library.activeSource">No photos or videos found.</template>
        <template v-else-if="library.paused">Scanning is paused.</template>
        <template v-else>Looking for photos and videos…</template>
      </p>
      <MediaGrid v-else class="min-h-0 grow" />

      <footer class="flex h-9 shrink-0 items-center px-4 text-xs text-muted">
        <span v-if="library.media.length">
          {{ formatCount(library.media.length) }}
          {{ library.media.length === 1 ? 'item' : 'items' }} ·
          {{ formatBytes(library.totalBytes) }}
        </span>
        <span v-else-if="library.loaded">No media yet</span>
      </footer>
    </main>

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
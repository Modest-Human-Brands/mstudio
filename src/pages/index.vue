<script setup lang="ts">
import { onMounted } from 'vue'

import EmptyLibrary from '@/components/EmptyLibrary.vue'
import LibrarySidebar from '@/components/LibrarySidebar.vue'
import MediaGrid from '@/components/MediaGrid.vue'
import { formatBytes, formatCount } from '@/library/format'
import { useLibraryStore } from '@/stores/library'

const library = useLibraryStore()
onMounted(() => library.start())
</script>

<template>
  <div class="flex">
    <LibrarySidebar />

    <main class="flex min-w-0 grow flex-col">
      <div
        v-if="library.activeSource"
        role="status"
        class="mx-3 mt-3 truncate rounded-lg border border-accent bg-accent/25 px-4 py-2 text-title"
      >
        Scanning {{ library.activeSource.path }}
        <template v-if="library.found"> · {{ formatCount(library.found) }} files found </template>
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
        @add="library.addFolder()"
      />
      <p
        v-else-if="library.loaded && !library.media.length"
        class="flex grow items-center justify-center text-muted"
      >
        {{ library.activeSource ? 'Looking for photos and videos…' : 'No photos or videos found.' }}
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
  </div>
</template>
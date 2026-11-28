<script setup lang="ts">
import { ref } from 'vue'

import { formatCount } from '@/library/format'
import { useLibraryStore } from '@/stores/library'
import AppIcon from './AppIcon.vue'

const library = useLibraryStore()
const confirming = ref<number | null>(null)

function status(id: number, scanned: boolean) {
  if (library.scanning.includes(id)) {
    const active = library.scanning[0] === id ? 'Scanning' : 'Waiting'
    return { label: library.paused ? 'Paused' : active, dot: 'bg-warning' }
  }
  if (scanned) return { label: 'Synced', dot: 'bg-success' }
  return { label: 'Not scanned', dot: 'bg-error' }
}

/** The last part of the path, or the drive itself. */
const shortName = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path

async function remove(id: number) {
  confirming.value = null
  await library.removeSource(id)
}
</script>

<template>
  <nav class="flex w-60 shrink-0 flex-col gap-4 overflow-y-auto border-r border-line p-3">
    <div class="flex h-8 shrink-0 items-center gap-2 rounded-lg bg-field pr-3 pl-2 text-title">
      <AppIcon name="library" class="size-4" />
      <span class="grow font-medium">All media</span>
      <span class="text-xs text-muted">{{ formatCount(library.media.length) }}</span>
    </div>

    <section class="flex flex-col gap-0.5">
      <header class="flex h-7 items-center justify-between px-2 text-xs font-medium text-muted">
        <h2>Sources</h2>
        <button
          type="button"
          class="cursor-pointer rounded p-0.5 hover:text-title"
          aria-label="Choose what to scan"
          title="Choose what to scan"
          @click="library.pickerOpen = true"
        >
          <AppIcon name="plus" class="size-3.5" />
        </button>
      </header>

      <ul class="flex flex-col gap-0.5">
        <li v-for="source in library.sources" :key="source.id" class="group">
          <div class="flex h-8 items-center gap-2 rounded-lg pr-3 pl-2" :title="source.path">
            <span
              class="size-1.5 shrink-0 rounded-full"
              :class="status(source.id, source.scanned).dot"
            />
            <span class="grow truncate font-medium">{{ shortName(source.path) }}</span>
            <span class="shrink-0 text-xs text-muted group-focus-within:hidden group-hover:hidden">
              {{ status(source.id, source.scanned).label }}
            </span>
            <button
              type="button"
              class="sr-only shrink-0 cursor-pointer text-xs text-muted group-focus-within:not-sr-only group-hover:not-sr-only hover:text-title"
              @click="confirming = source.id"
            >
              Remove
            </button>
          </div>
          <div v-if="confirming === source.id" class="rounded-lg border border-line p-2 text-xs">
            <p class="mb-2 break-words text-muted">
              Remove “{{ shortName(source.path) }}” from the library? Your files stay where they
              are.
            </p>
            <div class="flex gap-3">
              <button
                type="button"
                class="cursor-pointer font-medium text-title"
                @click="remove(source.id)"
              >
                Remove
              </button>
              <button type="button" class="cursor-pointer text-muted" @click="confirming = null">
                Cancel
              </button>
            </div>
          </div>
        </li>
      </ul>
    </section>
  </nav>
</template>
<script setup lang="ts">
/** The sources and their last test above the library, each leading to Connections. */
import { nextTick, ref, useTemplateRef, watch } from 'vue'
import { useResizeObserver } from '@vueuse/core'

import type { Source } from '@/library/api'
import { formatLatency, formatSpeed, stateOf, type State } from '@/library/connections'
import { sourceName } from '@/library/format'
import { useConnectionsStore } from '@/stores/connections'
import { useLibraryStore } from '@/stores/library'

const library = useLibraryStore()
const store = useConnectionsStore()

const DOTS: Record<State, string> = {
  online: 'bg-success',
  'sign-in': 'bg-warning',
  offline: 'bg-error',
}

function detail(source: Source) {
  const state = stateOf(source)
  if (state === 'sign-in') return 'Needs sign-in'
  if (state === 'offline') return 'Offline'
  const test = store.connections.get(source.id)?.test
  return test ? `${formatSpeed(test)} · ${formatLatency(test.latencyMs)}` : 'Not tested'
}

const row = useTemplateRef<HTMLElement>('row')
/** How many chips, from the start, there is room for. */
const room = ref(Number.POSITIVE_INFINITY)

/** Chips that do not fit wrap onto lines below, which are cut off. */
async function measure() {
  await nextTick()
  const chips = [...(row.value?.children ?? [])] as HTMLElement[]
  const top = chips[0]?.offsetTop
  const wrapped = chips.findIndex((chip) => chip.offsetTop !== top)
  room.value = wrapped < 0 ? Number.POSITIVE_INFINITY : wrapped
}

useResizeObserver(row, measure)
// Also after a scan or a drive coming and going.
watch(
  () => library.sources,
  async () => {
    await store.refresh()
    await measure()
  },
  { immediate: true },
)

function open(id: number | null) {
  store.selected = id
  library.screen = 'connections'
}
</script>

<template>
  <section class="flex items-center gap-2 border-b border-line px-4 py-2" aria-label="Connections">
    <h2 class="text-xs font-medium text-muted">Connections</h2>
    <div ref="row" class="relative flex h-7 min-w-0 grow flex-wrap gap-x-2 gap-y-4 overflow-hidden">
      <button
        v-for="(source, index) in library.sources"
        :key="source.id"
        type="button"
        class="flex h-7 max-w-full cursor-pointer items-center gap-2 rounded-lg bg-field px-2.5 text-xs whitespace-nowrap hover:bg-line"
        :class="{ invisible: index >= room }"
        :title="source.path"
        @click="open(source.id)"
      >
        <span class="size-2 shrink-0 rounded-full" :class="DOTS[stateOf(source)]" />
        <span class="truncate font-medium text-title">{{ sourceName(source) }}</span>
        <span class="text-muted">{{ detail(source) }}</span>
      </button>
    </div>
    <!-- A set width, so its label cannot change how many chips fit. -->
    <button
      type="button"
      class="h-9 w-24 shrink-0 cursor-pointer rounded-lg font-medium whitespace-nowrap text-muted hover:bg-field hover:text-title"
      @click="open(null)"
    >
      View all{{ room < library.sources.length ? ` ${library.sources.length}` : '' }}
    </button>
  </section>
</template>
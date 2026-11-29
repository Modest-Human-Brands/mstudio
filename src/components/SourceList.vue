<script setup lang="ts">
/**
 * A flow's sources, most preferred first: ticked to be included, and reordered
 * by dragging the grip or with the arrow keys on it.
 */
import { computed, nextTick, useTemplateRef } from 'vue'
import { useSortable } from '@vueuse/integrations/useSortable'

import type { Flow, SetupSource } from '@/library/migration'
import { formatRank, sourceName } from '@/library/format'
import { useSourceRows, type SourceRow } from '@/composables/useSourceRows'
import { useCheckStore } from '@/stores/migration'

const props = defineProps<{ flow: Flow }>()
const store = useCheckStore(props.flow)
const { rows, used, note } = useSourceRows(props.flow)

/** Changing a choice would end a running check. */
const checking = computed(() => store.progress?.status === 'checking')

/** The sources in order. Dragging one sets this. */
const order = computed({
  get: () => rows.value.map(({ choice }) => choice),
  set: (sources: SetupSource[]) => void store.setSources(sources),
})

const list = useTemplateRef<HTMLElement>('list')
// Tauri takes the browser's own drag and drop, so the pointer is followed.
useSortable(list, order, { handle: '.grip', animation: 150, forceFallback: true })

async function move(at: number, by: number, event: KeyboardEvent) {
  const to = at + by
  if (to < 0 || to >= order.value.length) return
  const sources = [...order.value]
  sources.splice(to, 0, ...sources.splice(at, 1))
  const grip = event.target as HTMLElement
  const saved = store.setSources(sources)
  await nextTick()
  grip.focus()
  await saved
}

function include(at: number, event: Event) {
  const included = (event.target as HTMLInputElement).checked
  return store.setSources(
    order.value.map((source, index) => (index === at ? { ...source, included } : source)),
  )
}

const warns = (row: SourceRow) => !row.source.online
</script>

<template>
  <!-- Each row is 64px and the gap 8px, as the connector lines expect. -->
  <ol ref="list" class="flex flex-col gap-2">
    <li
      v-for="(row, at) in rows"
      :key="row.source.id"
      class="flex h-16 shrink-0 items-center gap-1 rounded-lg border border-line pr-4"
      :class="{ 'bg-field': used(row) }"
    >
      <button
        type="button"
        class="grip flex h-full w-8 shrink-0 cursor-grab touch-none items-center justify-center rounded-l-lg text-muted hover:text-title active:cursor-grabbing"
        :aria-label="`Reorder ${sourceName(row.source)}`"
        title="Drag, or press the up and down arrow keys"
        @keydown.up.prevent="move(at, -1, $event)"
        @keydown.down.prevent="move(at, 1, $event)"
      >
        <svg viewBox="0 0 8 14" class="h-3.5 w-2" fill="currentColor" aria-hidden="true">
          <path d="M1 1h2v2H1zM5 1h2v2H5zM1 6h2v2H1zM5 6h2v2H5zM1 11h2v2H1zM5 11h2v2H5z" />
        </svg>
      </button>
      <label
        class="flex min-w-0 grow cursor-pointer items-center gap-3 has-disabled:cursor-default"
        :title="row.source.path"
      >
        <input
          type="checkbox"
          class="size-4 shrink-0 accent-accent"
          :checked="used(row)"
          :disabled="checking || row.choice.insideDestination"
          @change="include(at, $event)"
        />
        <span class="min-w-0" :class="{ 'opacity-60': !used(row) }">
          <span class="block truncate font-medium text-title">
            {{ sourceName(row.source) }}
          </span>
          <span class="block truncate text-xs text-muted">
            <span :class="{ 'text-warning': warns(row) }">{{ note(row) }}</span>
            · {{ row.source.path }}
          </span>
        </span>
      </label>
      <span class="shrink-0 text-xs text-muted">{{ formatRank(at + 1) }}</span>
    </li>
  </ol>
</template>
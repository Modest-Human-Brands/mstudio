<script setup lang="ts">
/** Why a removal waits, and what resuming it would still do. */
import { computed } from 'vue'

import { formatAmount, formatCount } from '@/library/format'
import { reachRows } from '@/library/reachRows'
import { useRemovalStore } from '@/stores/removal'
import RowList from './RowList.vue'

const removal = useRemovalStore()
const view = computed(() => removal.view!)

const handled = computed(
  () => `${formatCount(view.value.done)} of ${formatAmount(view.value.total, 'copy', 'copies')}`,
)

const title = computed(() =>
  view.value.lost
    ? `Removal paused · ${view.value.lost} stopped answering`
    : `Removal interrupted · ${handled.value} handled`,
)

const explanation = computed(() => {
  const { lost, restored, renamed } = view.value
  const place = lost?.startsWith('\\\\') ? 'share' : 'drive'
  const first = lost
    ? `${handled.value} are handled. Reconnect the ${place}, then resume. Nothing more is removed until you do.`
    : 'MStudio closed during the removal. Nothing more is removed until you resume.'
  return [
    first,
    !lost && 'Resume keeps to the list you confirmed and checks each copy again.',
    restored === 1 && '1 file that was waiting to be deleted has its name back.',
    restored > 1 &&
      `${formatCount(restored)} files that were waiting to be deleted have their names back.`,
    renamed === 1 &&
      '1 file is still waiting under its temporary name and gets its own name back when it can be reached.',
    renamed > 1 &&
      `${formatCount(renamed)} files are still waiting under temporary names and get their own names back when they can be reached.`,
  ]
    .filter(Boolean)
    .join(' ')
})

const percent = computed(() =>
  view.value.total ? Math.floor((view.value.done / view.value.total) * 100) : 0,
)

const rows = computed(() => {
  const still = view.value.still
  if (!still) return []
  const left = { label: 'Still to remove', value: formatAmount(still.copies, 'copy', 'copies') }
  return [left, ...reachRows(still)]
})
</script>

<template>
  <section role="status" class="flex shrink-0 flex-col gap-3 rounded-lg border border-warning p-4">
    <h2 class="text-xl/7 font-medium break-words text-title">{{ title }}</h2>
    <div
      role="progressbar"
      aria-label="Copies handled"
      aria-valuemin="0"
      aria-valuemax="100"
      :aria-valuenow="percent"
      class="h-1.5 overflow-hidden rounded-full bg-field"
    >
      <div class="h-full bg-accent" :style="{ width: `${percent}%` }" />
    </div>
    <p>{{ explanation }}</p>
  </section>
  <RowList :rows="rows" class="shrink-0" />
</template>
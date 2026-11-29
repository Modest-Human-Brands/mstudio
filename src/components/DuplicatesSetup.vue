<script setup lang="ts">
/** Where to look: the sources, and a summary of what a check would cover. */
import { computed } from 'vue'

import { formatAmount, formatBytes, sourceName } from '@/library/format'
import { useSourceRows } from '@/composables/useSourceRows'
import { useLibraryStore } from '@/stores/library'
import { useDuplicatesStore } from '@/stores/migration'
import AppIcon from './AppIcon.vue'
import SourceConnector from './SourceConnector.vue'
import SourceList from './SourceList.vue'

const library = useLibraryStore()
const duplicates = useDuplicatesStore()
const { rows, used, sizes } = useSourceRows('duplicates')

const covers = computed(() => {
  const included = rows.value.filter(used)
  let items = 0
  let bytes = 0
  for (const { source } of included) {
    items += source.count
    bytes += sizes.value.get(source.id) ?? 0
  }
  return `${formatAmount(items, 'item')} · ${formatBytes(bytes)}`
})

const which = computed(() => {
  const included = rows.value.filter(used)
  const count = `${included.length} of ${formatAmount(rows.value.length, 'source')}.`
  const out = rows.value.filter((row) => !used(row)).map((row) => sourceName(row.source))
  const offline = included.filter((row) => !row.source.online)
  const notes = [count]
  if (out.length) notes.push(`Left out: ${out.join(', ')}.`)
  if (offline.length) {
    notes.push(
      `${offline.map((row) => sourceName(row.source)).join(', ')}: offline, not rechecked.`,
    )
  }
  return notes.join(' ')
})

const STEPS = [
  { icon: 'search', text: 'Check: reads files, changes nothing' },
  { icon: 'eye', text: 'Review: watch each group, pick what to keep' },
  { icon: 'trash', text: 'Remove: coming in a later version' },
] as const
</script>

<template>
  <section aria-label="Sources" class="flex flex-col gap-2">
    <div class="grid grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)] items-start gap-y-2">
      <h2 class="col-span-3 font-medium text-title">Sources, most preferred first</h2>

      <SourceList flow="duplicates" />
      <SourceConnector :included="rows.map(used)" />
      <section
        aria-label="What this check covers"
        class="flex flex-col gap-2.5 self-center rounded-xl border border-line bg-raised p-5"
      >
        <p class="text-xs font-medium text-muted">This check covers</p>
        <p class="text-2xl font-medium text-title">{{ covers }}</p>
        <p class="text-muted">{{ which }}</p>
        <ol class="flex flex-col gap-2.5 border-t border-line pt-2.5">
          <li v-for="step in STEPS" :key="step.icon" class="flex items-center gap-3">
            <AppIcon :name="step.icon" class="size-5 shrink-0 text-title" />
            {{ step.text }}
          </li>
        </ol>
      </section>

      <button
        type="button"
        class="flex h-11 cursor-pointer items-center justify-center gap-2 rounded-lg border border-dashed border-line font-medium text-muted enabled:hover:bg-field enabled:hover:text-title disabled:cursor-default disabled:opacity-40"
        :disabled="duplicates.progress?.status === 'checking'"
        @click="library.pickerOpen = true"
      >
        <AppIcon name="plus" class="size-4" />
        Add source
      </button>
    </div>

    <p class="text-xs text-muted">
      The higher source decides which copy is suggested to keep. Drag a source, or select its grip
      and press the up or down arrow.
    </p>
  </section>
</template>
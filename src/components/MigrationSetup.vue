<script setup lang="ts">
/** The sources on the left, joined to the destination on the right. */
import { computed, ref } from 'vue'

import { destinationName, formatAmount, formatBytes } from '@/library/format'
import { useSourceRows } from '@/composables/useSourceRows'
import { useLibraryStore } from '@/stores/library'
import { useMigrationStore } from '@/stores/migration'
import ActionButton from './ActionButton.vue'
import AppIcon from './AppIcon.vue'
import DestinationPicker from './DestinationPicker.vue'
import SourceConnector from './SourceConnector.vue'
import SourceList from './SourceList.vue'

const library = useLibraryStore()
const migration = useMigrationStore()
const { rows, used } = useSourceRows('migration')

/** Changing a choice would end a running check. */
const checking = computed(() => migration.progress?.status === 'checking')
const destination = computed(() => migration.setup?.destination ?? null)

const covers = computed(() => {
  const included = rows.value.filter(used)
  const items = included.reduce((sum, { source }) => sum + source.count, 0)
  // The free space is measured by a check.
  const free = migration.plan?.summary.free ?? null
  return [
    destination.value,
    free !== null && `${formatBytes(free)} free`,
    `checks ${formatAmount(items, 'item')} from ${formatAmount(included.length, 'source')}`,
  ]
    .filter(Boolean)
    .join(' · ')
})

const STEPS = [
  { icon: 'search', text: 'Check: reads files, changes nothing' },
  { icon: 'eye', text: 'Review: watch each group, pick which copy is sent' },
  { icon: 'transfer', text: 'Move: coming in a later version' },
] as const

const choosing = ref(false)
</script>

<template>
  <section aria-label="Sources and destination" class="flex flex-col gap-2">
    <div class="grid grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)] items-start gap-y-2">
      <h2 class="col-span-3 font-medium text-title">Sources, most preferred first</h2>

      <SourceList flow="migration" />
      <SourceConnector :included="rows.map(used)" />
      <section
        aria-label="Destination"
        class="flex min-w-0 flex-col gap-2.5 self-center rounded-xl border bg-raised p-5"
        :class="destination ? 'border-line' : 'border-dashed border-muted'"
      >
        <p class="text-xs font-medium text-muted">Destination</p>
        <template v-if="destination">
          <p class="text-2xl font-medium break-words text-title">
            {{ destinationName(destination) }}
          </p>
          <p class="break-all text-muted">{{ covers }}</p>
        </template>
        <p v-else class="text-muted">A drive, a NAS share or a folder.</p>
        <ActionButton
          icon="folder"
          class="self-start"
          :disabled="checking"
          @click="choosing = true"
        >
          {{ destination ? 'Change destination' : 'Choose destination' }}
        </ActionButton>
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
        :disabled="checking"
        @click="library.pickerOpen = true"
      >
        <AppIcon name="plus" class="size-4" />
        Add source
      </button>
    </div>

    <p class="text-xs text-muted">
      When sources hold the same file, the copy from the higher source is suggested. Drag a source,
      or select its grip and press the up or down arrow.
    </p>

    <DestinationPicker v-if="choosing" @close="choosing = false" />
  </section>
</template>
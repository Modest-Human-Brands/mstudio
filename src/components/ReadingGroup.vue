<script setup lang="ts">
/** The group being read completely, and how far into its largest file. */
import { computed } from 'vue'

import { formatBytes, formatCount } from '@/library/format'
import { iconOf } from '@/library/kind'
import { useSourceLabels } from '@/composables/useSourceLabels'
import type { Flow } from '@/library/migration'
import { useCheckStore } from '@/stores/migration'
import AppIcon from './AppIcon.vue'

const props = defineProps<{ flow: Flow }>()
const store = useCheckStore(props.flow)
const { place } = useSourceLabels(props.flow)

const live = computed(() => store.progress?.live)
const file = computed(() =>
  live.value?.reading.reduce<(typeof live.value.reading)[number] | undefined>(
    (largest, next) => (!largest || next.size > largest.size ? next : largest),
    undefined,
  ),
)
const sources = computed(() => {
  const names = (live.value?.groupSources ?? []).map(place)
  const once = [...new Set(names)]
  return `Reading each copy completely: ${names.length} on ${once.join(' and ')}`
})
</script>

<template>
  <div v-if="live && file" class="flex items-center gap-3 rounded-md bg-field px-3 py-2">
    <AppIcon :name="iconOf(file.name)" class="size-5 shrink-0" />
    <div class="min-w-0">
      <p class="truncate font-medium text-title">
        Reading now: {{ file.name }} · group {{ formatCount(live.groupsDone + 1) }} of
        {{ formatCount(live.groups) }}
      </p>
      <p class="truncate text-xs text-muted">
        {{ sources }} · {{ place(file.source) }}: {{ formatBytes(file.done) }} of
        {{ formatBytes(file.size) }}
      </p>
    </div>
  </div>
</template>
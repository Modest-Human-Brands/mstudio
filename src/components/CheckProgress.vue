<script setup lang="ts">
/** A running check: its steps, a bar and how long the current step has left. */
import { computed } from 'vue'
import { useNow } from '@vueuse/core'

import type { Flow } from '@/library/migration'
import { rate, timeLeft } from '@/library/eta'
import { formatBytes, formatCount } from '@/library/format'
import { useCheckStore } from '@/stores/migration'

const props = defineProps<{ flow: Flow }>()
const store = useCheckStore(props.flow)

/** In the order they run. The names are the backend's. */
const STAGES = [
  'Getting ready',
  ...(props.flow === 'migration' ? ['Reading the destination'] : []),
  'Comparing samples',
  'Checking matches completely',
]
const current = computed(() => STAGES.indexOf(store.progress?.stage ?? ''))

// The estimate moves each second, also while no progress arrives.
const now = useNow({ interval: 1000 })

const percent = computed(() => {
  const progress = store.progress
  return progress?.total ? Math.min(100, Math.floor((progress.done / progress.total) * 100)) : null
})

const detail = computed(() => {
  const progress = store.progress
  if (!progress) return ''
  const { done, total, bytes, paused } = progress
  const parts: string[] = []
  if (paused) parts.push('Paused')
  if (percent.value !== null) parts.push(`${percent.value}%`)
  const speed = paused ? null : rate(store.samples, now.value.getTime())
  if (total && !paused) {
    parts.push(
      speed === null
        ? 'Estimating time left…'
        : `${timeLeft(Math.max(0, total - done) / speed)} in this step (estimate)`,
    )
  }
  if (total && bytes) {
    parts.push(`${formatBytes(done)} of ${formatBytes(total)} read`)
    if (speed !== null) parts.push(`${formatBytes(speed)}/s`)
  } else if (total) {
    parts.push(`${formatCount(done)} of ${formatCount(total)} files`)
  } else if (done) {
    // How many there are is not known until the listing ends.
    parts.push(`${formatCount(done)} files found so far`)
  }
  return parts.join(' · ')
})
</script>

<template>
  <section
    aria-label="Check progress"
    class="flex flex-col gap-2 rounded-lg border border-line p-4"
  >
    <ol class="flex flex-wrap gap-x-6 text-xs">
      <li
        v-for="(stage, at) in STAGES"
        :key="stage"
        :class="at < current ? 'text-success' : at === current ? 'text-title' : 'text-muted'"
        :aria-current="at === current ? 'step' : undefined"
      >
        {{ at < current ? '✓' : at + 1 }} {{ stage }}
      </li>
    </ol>
    <div
      role="progressbar"
      :aria-label="store.progress?.stage"
      aria-valuemin="0"
      aria-valuemax="100"
      :aria-valuenow="percent ?? undefined"
      class="h-1.5 overflow-hidden rounded-full bg-field"
    >
      <div v-if="percent !== null" class="h-full bg-accent" :style="{ width: `${percent}%` }" />
      <div
        v-else
        class="unknown h-full w-1/3 bg-accent"
        :class="{ '[animation-play-state:paused]': store.progress?.paused }"
      />
    </div>
    <p class="text-xs text-title">{{ detail }}</p>
  </section>
</template>

<style scoped>
/* A moving bar while the total is not known. */
.unknown {
  animation: slide 1.5s linear infinite;
}

@keyframes slide {
  from {
    transform: translateX(-100%);
  }
  to {
    transform: translateX(300%);
  }
}
</style>
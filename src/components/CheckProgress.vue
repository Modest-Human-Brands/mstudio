<script setup lang="ts">
/** A running check: its steps, a bar and how long the current step has left. */
import { computed } from 'vue'
import { useNow } from '@vueuse/core'

import type { Flow } from '@/library/migration'
import { rate, timeLeft } from '@/library/eta'
import { formatAmount, formatBytes, formatCount } from '@/library/format'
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

/** Each step, with what it has found or is doing. */
const steps = computed(() =>
  STAGES.map((stage, at) => {
    const live = store.progress?.live
    const notes: string[] = [stage]
    if (at < current.value) {
      if (stage === 'Getting ready' && live) {
        notes.push(`${formatAmount(live.items, 'item')} listed`)
      }
      if (stage === 'Comparing samples' && live) {
        notes.push(`${formatCount(live.matched)} likely`)
      }
    } else if (at === current.value) {
      notes.push('now')
      if (stage === 'Checking matches completely' && live?.groups) {
        notes.push(`${formatCount(live.groupsDone)} of ${formatAmount(live.groups, 'group')}`)
      }
    } else if (at === current.value + 1) {
      notes.push('next')
    }
    return { stage, text: notes.join(' · ') }
  }),
)

// The estimate moves each second, also while no progress arrives.
const now = useNow({ interval: 1000 })

const percent = computed(() => {
  const progress = store.progress
  return progress?.total ? Math.min(100, Math.floor((progress.done / progress.total) * 100)) : null
})

const detail = computed(() => {
  const progress = store.progress
  if (!progress) return ''
  const { done, total, bytes, paused, live } = progress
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
    if (props.flow === 'duplicates') parts.push('biggest savings first')
  } else if (total) {
    parts.push(`${formatCount(done)} of ${formatCount(total)} files`)
    if (live?.read) parts.push(`${formatBytes(live.read)} read`)
    if (speed !== null) parts.push(`${formatCount(Math.round(speed))} files/s`)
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
    class="flex flex-col gap-3 rounded-lg border border-line p-4"
  >
    <ol class="flex flex-wrap items-center gap-x-7 gap-y-1 text-xs">
      <li
        v-for="(step, at) in steps"
        :key="step.stage"
        :class="
          at < current
            ? 'text-success'
            : at === current
              ? 'text-sm font-medium text-title'
              : 'text-muted'
        "
        :aria-current="at === current ? 'step' : undefined"
      >
        <span class="mr-1.5">{{ at < current ? '✓' : at + 1 }}</span>
        <span>{{ step.text }}</span>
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
    <p class="text-xs text-body">{{ detail }}</p>
    <slot />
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
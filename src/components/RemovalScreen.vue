<script setup lang="ts">
/** A removal while it runs or waits to be resumed, then its report. */
import { computed } from 'vue'
import { useNow } from '@vueuse/core'

import { rate, timeLeft } from '@/library/eta'
import { formatAmount, formatBytes, formatCount } from '@/library/format'
import { useSourceLabels } from '@/composables/useSourceLabels'
import { useSourceRows } from '@/composables/useSourceRows'
import { useLibraryStore } from '@/stores/library'
import { useDuplicatesStore } from '@/stores/migration'
import { useRemovalStore } from '@/stores/removal'
import ActionButton from './ActionButton.vue'
import ActionFooter from './ActionFooter.vue'
import RemovalInterrupted from './RemovalInterrupted.vue'

const library = useLibraryStore()
const duplicates = useDuplicatesStore()
const removal = useRemovalStore()
const { rows, used } = useSourceRows('duplicates')
const { place } = useSourceLabels('duplicates')

const view = computed(() => removal.view!)
const running = computed(() => view.value.status === 'removing')
const interrupted = computed(() => view.value.status === 'interrupted')
/** Not over yet, so the latest removals are listed instead of a report. */
const unfinished = computed(() => running.value || interrupted.value)

const where = computed(() => {
  const [first, ...rest] = rows.value.filter(used)
  if (!first) return 'Duplicates'
  const more = rest.length ? ` + ${formatAmount(rest.length, 'source')}` : ''
  return `${place(first.source.id)}${more}`
})

const state = computed(() => {
  const { status, skippedCount, notReached } = view.value
  if (status === 'removing') return 'Removing extra copies'
  if (status === 'interrupted') return 'Interrupted'
  const word = {
    done: 'finished',
    stopped: notReached ? 'ended' : 'stopped',
    failed: 'stopped by MStudio',
  }
  const skipped = skippedCount ? ` · ${formatAmount(skippedCount, 'copy', 'copies')} skipped` : ''
  return `Removal ${word[status as keyof typeof word] ?? ''}${skipped}`
})

// The estimate moves each second, also while no progress arrives.
const now = useNow({ interval: 1000 })

const percent = computed(() =>
  view.value.total ? Math.floor((view.value.done / view.value.total) * 100) : 0,
)

const headline = computed(() => {
  if (view.value.paused) return `${percent.value}% · Paused`
  const speed = rate(removal.samples, now.value.getTime())
  const left =
    speed === null
      ? 'Estimating time left…'
      : `${timeLeft((view.value.total - view.value.done) / speed)} (estimate)`
  return `${percent.value}% · ${left}`
})

const detail = computed(() => {
  const { done, total, doneBytes, totalBytes, now: path } = view.value
  return [
    `${formatCount(done)} of ${formatAmount(total, 'copy', 'copies')}`,
    `${formatBytes(doneBytes)} of ${formatBytes(totalBytes)}`,
    path && `Now: ${path}`,
  ]
    .filter(Boolean)
    .join(' · ')
})

const totals = computed(() => {
  const { recycled, deleted, deletedBytes, recycledBytes, skippedCount, extraKept } = view.value
  const { notReached, renamed } = view.value
  const found = [
    { value: formatCount(recycled), label: 'moved to the Recycle Bin' },
    { value: formatCount(deleted), label: 'deleted permanently' },
    { value: formatCount(skippedCount), label: 'skipped, copies stay' },
    { value: formatBytes(deletedBytes), label: 'freed now · Recycle Bin not counted' },
  ]
  if (recycledBytes) {
    found.push({ value: formatBytes(recycledBytes), label: 'waiting in the Recycle Bin' })
  }
  if (!unfinished.value) {
    found.push({ value: formatCount(extraKept), label: 'extra copies you kept' })
    if (notReached) {
      found.push({ value: formatCount(notReached), label: 'not reached, copies stay' })
    }
    if (renamed) {
      found.push({ value: formatCount(renamed), label: 'files waiting to get their names back' })
    }
  }
  return found
})

/** The report gives way to the setup, whose results are out of date. */
async function leave(next: 'library' | 'check' | 'setup') {
  await removal.close()
  await duplicates.open()
  if (next === 'library') library.screen = 'library'
  if (next === 'check') await duplicates.start()
}
</script>

<template>
  <div class="flex min-h-0 grow flex-col">
    <div class="flex min-h-0 grow flex-col gap-3 px-6 py-4">
      <h1 class="sr-only">{{ state }}</h1>
      <p
        v-if="removal.error || view.error"
        role="alert"
        class="shrink-0 rounded-lg border border-error px-4 py-2 break-words"
      >
        {{ removal.error ?? view.error }}
      </p>
      <header class="flex shrink-0 flex-wrap items-baseline gap-x-3 rounded-lg bg-field px-4 py-3">
        <p class="font-medium text-title">{{ where }}</p>
        <p class="text-xs text-muted">
          {{ state }}
        </p>
      </header>

      <section
        v-if="running"
        aria-label="Removal progress"
        class="flex shrink-0 flex-col gap-3 rounded-lg border border-line p-4"
      >
        <p class="text-xl/7 font-medium text-title">{{ headline }}</p>
        <div
          role="progressbar"
          aria-label="Removing extra copies"
          aria-valuemin="0"
          aria-valuemax="100"
          :aria-valuenow="percent"
          class="h-1.5 overflow-hidden rounded-full bg-field"
        >
          <div class="h-full bg-accent" :style="{ width: `${percent}%` }" />
        </div>
        <p class="truncate text-xs text-body" :title="view.now">{{ detail }}</p>
        <ol class="flex gap-x-7 text-xs">
          <li
            v-for="(step, at) in ['Checking the kept copy', 'Removing the extra copy']"
            :key="step"
            :class="(at === 0) === view.checking ? 'text-sm font-medium text-title' : 'text-muted'"
            :aria-current="(at === 0) === view.checking ? 'step' : undefined"
          >
            <span class="mr-1.5">{{ at + 1 }}</span>
            {{ step }}
          </li>
        </ol>
      </section>

      <RemovalInterrupted v-if="interrupted" />

      <dl class="flex shrink-0 flex-wrap gap-x-8 gap-y-1 px-1">
        <div v-for="total in totals" :key="total.label" class="flex flex-col">
          <dt class="order-2 text-xs text-muted">{{ total.label }}</dt>
          <dd class="text-xl/7 font-medium text-title">{{ total.value }}</dd>
        </div>
      </dl>

      <section
        v-if="unfinished"
        aria-label="Latest first"
        class="min-h-24 grow basis-0 overflow-y-auto rounded-lg border border-line p-4"
      >
        <h2 class="mb-2 text-xs text-muted">Latest first</h2>
        <ul class="flex flex-col gap-2">
          <li
            v-for="(entry, at) in view.recent"
            :key="at"
            class="break-all"
            :class="entry.ok ? 'text-title' : 'text-warning'"
          >
            {{ entry.ok ? '✓' : '!' }} {{ entry.text }}
          </li>
        </ul>
      </section>

      <section
        v-else
        aria-label="Skipped copies"
        class="min-h-24 grow basis-0 overflow-y-auto rounded-lg border border-line p-4"
      >
        <p v-if="!view.skippedCount" class="text-muted">No copy was skipped.</p>
        <template v-else>
          <div class="mb-2 flex flex-wrap items-center gap-3">
            <h2 class="grow text-xs text-muted">Skipped copies · they were not removed</h2>
            <ActionButton
              v-if="view.status !== 'failed'"
              icon="sync"
              :disabled="removal.busy"
              @click="removal.retry(null)"
            >
              Retry all {{ formatCount(view.skippedCount) }}
            </ActionButton>
          </div>
          <ul class="flex flex-col gap-2">
            <li v-for="copy in view.skipped" :key="copy.id" class="flex items-center gap-3">
              <p class="min-w-0 grow break-all">
                <span class="text-title" :title="copy.folder">{{ copy.name }}</span>
                · {{ copy.reason }}
                <span class="block text-xs text-muted">{{ copy.folder }}</span>
              </p>
              <ActionButton
                v-if="view.status !== 'failed'"
                icon="sync"
                :disabled="removal.busy"
                :aria-label="`Retry ${copy.name}`"
                @click="removal.retry([copy.id])"
              >
                Retry
              </ActionButton>
            </li>
          </ul>
          <p v-if="view.skippedCount > view.skipped.length" class="mt-2 text-xs text-muted">
            {{ formatCount(view.skippedCount - view.skipped.length) }} more are not listed. Retry
            all includes them.
          </p>
        </template>
      </section>
    </div>

    <ActionFooter v-if="running">
      Stop can’t undo what is already removed. Everything not yet reached stays.
      <template #actions>
        <ActionButton icon="stop" kind="ghost" @click="removal.stop()">Stop</ActionButton>
        <ActionButton
          :icon="view.paused ? 'play' : 'pause'"
          @click="removal.setPaused(!view.paused)"
        >
          {{ view.paused ? 'Resume' : 'Pause' }}
        </ActionButton>
      </template>
    </ActionFooter>
    <ActionFooter v-else-if="interrupted">
      End removal keeps what is already removed. Everything else stays.
      <template #actions>
        <ActionButton icon="close" kind="ghost" :disabled="removal.busy" @click="removal.end()">
          End removal
        </ActionButton>
        <ActionButton icon="play" kind="primary" :disabled="removal.busy" @click="removal.resume()">
          Resume removal
        </ActionButton>
      </template>
    </ActionFooter>
    <ActionFooter v-else>
      Files in the Recycle Bin free no space until you empty it.
      <template #actions>
        <ActionButton icon="edit" kind="ghost" @click="leave('setup')">Edit sources</ActionButton>
        <ActionButton icon="sync" @click="leave('check')">Check again</ActionButton>
        <ActionButton icon="library" kind="primary" @click="leave('library')">
          Back to library
        </ActionButton>
      </template>
    </ActionFooter>
  </div>
</template>
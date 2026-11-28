<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'

import type { Summary } from '@/library/migration'
import { formatBytes, formatCount } from '@/library/format'
import { useMigrationStore } from '@/stores/migration'
import DuplicateGroups from './DuplicateGroups.vue'
import MigrationSetup from './MigrationSetup.vue'

const migration = useMigrationStore()
onMounted(() => migration.open())

const status = computed(() => migration.progress?.status ?? 'idle')
const changing = ref(false)
const hasResults = computed(() => status.value !== 'idle' && status.value !== 'failed')
const showSetup = computed(() => changing.value || !hasResults.value)
// A new check shows its progress.
watch(status, (now) => now === 'checking' && (changing.value = false))

const amount = (count: number, one: string, many = `${one}s`) =>
  `${formatCount(count)} ${count === 1 ? one : many}`

const done = computed(() => {
  const progress = migration.progress
  if (!progress?.total) return null
  const show = progress.bytes ? formatBytes : formatCount
  return {
    text: `${show(progress.done)} of ${show(progress.total)}${progress.bytes ? '' : ' files'}`,
    percent: Math.min(100, (progress.done / progress.total) * 100),
  }
})

function space({ free, toCopy }: Summary) {
  if (free === null) return { value: 'Unknown', note: 'free space', short: false }
  const missing = toCopy.bytes - free
  return missing > 0
    ? { value: formatBytes(free), note: `free · ${formatBytes(missing)} short`, short: true }
    : { value: formatBytes(free), note: 'free · it fits', short: false }
}

const cards = computed(() => {
  const summary = migration.plan?.summary
  if (!summary) return []
  const { toCopy, already, avoided } = summary
  const room = space(summary)
  return [
    {
      title: 'To copy',
      value: formatBytes(toCopy.bytes),
      note: amount(toCopy.count, 'item'),
    },
    {
      title: 'Already in destination',
      value: formatBytes(already.bytes),
      note: amount(already.count, 'copy', 'copies'),
    },
    {
      title: 'Extra copies not sent',
      value: formatBytes(avoided.bytes),
      note: amount(avoided.count, 'copy', 'copies'),
    },
    { title: 'Destination space', value: room.value, note: room.note, warn: room.short },
  ]
})

const notes = computed(() => {
  const summary = migration.plan?.summary
  if (!summary) return []
  const { confirmed, likely, unchecked, offline, doubtful, kept } = summary
  const same = migration.progress?.sameFile ?? 0
  const groups = `${amount(confirmed, 'group')} confirmed`
  return [
    likely ? `${groups} · ${formatCount(likely)} likely` : groups,
    unchecked && `${amount(unchecked, 'item')} could not be read and count as unique`,
    offline && `${amount(offline, 'item')} on offline sources, not rechecked`,
    same && `${amount(same, 'address', 'addresses')} led to a file already counted`,
    doubtful && `${amount(doubtful, 'copy', 'copies')} may be one file reached two ways`,
    kept.count && `${amount(kept.count, 'original')} will stay in place`,
  ].filter(Boolean) as string[]
})

const showRenames = ref(false)
</script>

<template>
  <div class="flex min-h-0 flex-col gap-4 overflow-y-auto p-4 *:shrink-0">
    <header class="flex items-start gap-3">
      <div class="min-w-0 grow">
        <h1 class="text-lg font-semibold text-title">Duplicates and move</h1>
        <p class="text-xs text-muted">
          Preview only: MStudio reads your files. It copies, moves and deletes nothing.
        </p>
      </div>
      <template v-if="status === 'checking'">
        <button
          type="button"
          class="cursor-pointer rounded-lg px-4 py-1.5 font-medium text-title hover:bg-field"
          @click="migration.setPaused(!migration.progress?.paused)"
        >
          {{ migration.progress?.paused ? 'Resume' : 'Pause' }}
        </button>
        <button
          type="button"
          class="cursor-pointer rounded-lg bg-raised px-4 py-1.5 font-medium text-title hover:bg-field"
          @click="migration.stop()"
        >
          Stop
        </button>
      </template>
      <template v-else-if="!showSetup">
        <button
          type="button"
          class="cursor-pointer rounded-lg px-4 py-1.5 font-medium text-title hover:bg-field"
          @click="changing = true"
        >
          Change sources or destination
        </button>
        <button
          type="button"
          class="cursor-pointer rounded-lg bg-raised px-4 py-1.5 font-medium text-title hover:bg-field"
          @click="migration.start()"
        >
          Check again
        </button>
      </template>
      <button
        v-else-if="changing && hasResults"
        type="button"
        class="cursor-pointer rounded-lg px-4 py-1.5 font-medium text-title hover:bg-field"
        @click="changing = false"
      >
        Back to results
      </button>
    </header>

    <p
      v-if="migration.error || migration.progress?.error"
      role="alert"
      class="rounded-lg border border-error px-4 py-2 break-words"
    >
      {{ migration.error ?? migration.progress?.error }}
    </p>

    <MigrationSetup v-if="showSetup" class="w-full max-w-180" />

    <template v-else>
      <p v-if="migration.setup?.destination" class="truncate text-xs text-muted">
        Destination: {{ migration.setup.destination }}
      </p>
      <div v-if="status === 'checking'" role="status" class="flex flex-col gap-1">
        <p class="text-title">
          {{ migration.progress?.paused ? 'Paused · ' : '' }}{{ migration.progress?.stage }}
          <span v-if="done" class="text-muted">· {{ done.text }}</span>
        </p>
        <div class="h-1 overflow-hidden rounded-full bg-field">
          <div class="h-full bg-accent" :style="{ width: `${done?.percent ?? 0}%` }" />
        </div>
      </div>
      <p v-else-if="status === 'stopped'" role="status" class="text-warning">
        Stopped before the end. Check again to continue; what was read is remembered.
      </p>

      <dl v-if="cards.length" class="grid grid-cols-4 gap-3">
        <div v-for="card in cards" :key="card.title" class="rounded-lg border border-line p-3">
          <dt class="truncate text-xs text-muted">{{ card.title }}</dt>
          <dd class="text-xl font-semibold" :class="card.warn ? 'text-error' : 'text-title'">
            {{ card.value }}
          </dd>
          <dd class="truncate text-xs" :class="card.warn ? 'text-error' : 'text-muted'">
            {{ card.note }}
          </dd>
        </div>
      </dl>

      <ul v-if="notes.length" class="flex flex-wrap gap-x-4 text-xs text-muted">
        <li v-for="note in notes" :key="note">{{ note }}</li>
        <li v-if="migration.plan?.summary.renamed">
          <button
            type="button"
            class="cursor-pointer text-title underline"
            :aria-expanded="showRenames"
            @click="showRenames = !showRenames"
          >
            {{ amount(migration.plan.summary.renamed, 'item') }} would get a number added
          </button>
        </li>
      </ul>

      <div
        v-if="showRenames && migration.plan?.renames.length"
        class="max-h-40 shrink-0 overflow-y-auto rounded-lg border border-line p-3 text-xs"
      >
        <p class="mb-2 text-muted">
          A different file has the same name at the destination.
          <template v-if="migration.plan.summary.renamed > migration.plan.renames.length">
            The first {{ formatCount(migration.plan.renames.length) }} are listed.
          </template>
        </p>
        <ul class="flex flex-col gap-1">
          <li v-for="rename in migration.plan.renames" :key="rename.from" class="break-all">
            {{ rename.from }} <span class="text-muted">→</span> {{ rename.to }}
          </li>
        </ul>
      </div>

      <DuplicateGroups
        v-if="migration.plan?.groups.length"
        :groups="migration.plan.groups"
        class="min-h-80 grow basis-0"
      />
      <p v-else-if="status === 'done'" class="flex grow items-center justify-center text-muted">
        No duplicates found.
      </p>
    </template>
  </div>
</template>
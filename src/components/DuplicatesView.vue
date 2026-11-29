<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'

import { formatBytes, formatCount } from '@/library/format'
import { useLibraryStore } from '@/stores/library'
import { useDuplicatesStore } from '@/stores/migration'
import CheckProgress from './CheckProgress.vue'
import DuplicateGroups from './DuplicateGroups.vue'
import MigrationSetup from './MigrationSetup.vue'

const library = useLibraryStore()
const duplicates = useDuplicatesStore()
onMounted(() => duplicates.open())
// A changed library has other sources, and its results no longer apply.
watch(
  () => [library.pickerOpen, library.sources.map((source) => source.id).join()],
  () => !library.pickerOpen && duplicates.open(),
)

const status = computed(() => duplicates.progress?.status ?? 'idle')
const checking = computed(() => status.value === 'checking')
const hasResults = computed(() => status.value !== 'idle' && status.value !== 'failed')

/** Results take the setup's place until it is asked for. */
const editing = ref(false)
watch(status, () => (editing.value = false))

const amount = (count: number, one: string, many = `${one}s`) =>
  `${formatCount(count)} ${count === 1 ? one : many}`

const headline = computed(() => {
  const summary = duplicates.plan?.summary
  const groups = (summary?.confirmed ?? 0) + (summary?.likely ?? 0)
  const found = amount(groups, 'duplicate group')
  if (checking.value) return `Checking for duplicates · ${found} so far`
  if (status.value === 'stopped') return `Stopped before the end · ${found}`
  const extra = summary?.avoided.bytes
  return extra ? `${found} · ${formatBytes(extra)} in extra copies` : found
})

const notes = computed(() => {
  const summary = duplicates.plan?.summary
  if (!summary) return []
  const { likely, unchecked, offline, doubtful } = summary
  const same = duplicates.progress?.sameFile ?? 0
  return [
    likely && `${amount(likely, 'group')} only likely: samples match, not yet read completely`,
    unchecked && `${amount(unchecked, 'item')} could not be read and are not compared`,
    offline && `${amount(offline, 'item')} on offline sources, not rechecked`,
    same && `${amount(same, 'address', 'addresses')} led to a file already counted`,
    doubtful && `${amount(doubtful, 'copy', 'copies')} may be one file reached two ways`,
  ].filter(Boolean) as string[]
})

const quiet = 'cursor-pointer rounded-lg px-4 py-1.5 font-medium text-title hover:bg-field'
const raised =
  'cursor-pointer rounded-lg bg-raised px-4 py-1.5 font-medium text-title hover:bg-field'
</script>

<template>
  <div class="flex min-h-0 flex-col gap-4 overflow-y-auto p-4 *:shrink-0">
    <header>
      <h1 class="text-lg font-semibold text-title">Duplicates</h1>
      <p class="text-xs text-muted">
        Choose where to look. MStudio finds exact copies where they are. This version removes and
        moves nothing.
      </p>
    </header>

    <p
      v-if="duplicates.error || duplicates.progress?.error"
      role="alert"
      class="rounded-lg border border-error px-4 py-2 break-words"
    >
      {{ duplicates.error ?? duplicates.progress?.error }}
    </p>

    <div v-if="hasResults" class="flex items-center gap-2 rounded-lg bg-raised py-2 pr-2 pl-4">
      <p role="status" class="min-w-0 grow font-medium text-title">{{ headline }}</p>
      <template v-if="checking">
        <button type="button" :class="quiet" @click="duplicates.stop()">Stop</button>
        <button
          type="button"
          :class="quiet"
          @click="duplicates.setPaused(!duplicates.progress?.paused)"
        >
          {{ duplicates.progress?.paused ? 'Resume' : 'Pause' }}
        </button>
      </template>
      <template v-else>
        <button type="button" :class="quiet" :aria-expanded="editing" @click="editing = !editing">
          {{ editing ? 'Hide sources' : 'Edit sources' }}
        </button>
        <button type="button" :class="raised" @click="duplicates.start()">Check again</button>
      </template>
    </div>

    <MigrationSetup v-if="!hasResults || editing" flow="duplicates" />

    <CheckProgress v-if="checking" flow="duplicates" />

    <template v-if="hasResults">
      <p v-if="status === 'stopped'" class="text-warning">
        Check again to continue; what was read is remembered.
      </p>

      <ul v-if="notes.length" class="flex flex-wrap gap-x-4 text-xs text-muted">
        <li v-for="note in notes" :key="note">{{ note }}</li>
      </ul>

      <DuplicateGroups
        v-if="duplicates.plan?.groups.length"
        :groups="duplicates.plan.groups"
        flow="duplicates"
        class="min-h-80 grow basis-0"
      />
      <p v-else-if="status === 'done'" class="flex grow items-center justify-center text-muted">
        No duplicates found.
      </p>
    </template>
  </div>
</template>
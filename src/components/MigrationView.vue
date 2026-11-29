<script setup lang="ts">
/** Migration: choose sources and a destination, watch the check, then review. */
import { computed, onMounted, ref, watch } from 'vue'

import {
  destinationName,
  formatAmount,
  formatBytes,
  formatCount,
  formatDuration,
} from '@/library/format'
import { useSourceRows } from '@/composables/useSourceRows'
import { useLibraryStore } from '@/stores/library'
import { useMigrationStore } from '@/stores/migration'
import ActionButton from './ActionButton.vue'
import ActionFooter from './ActionFooter.vue'
import CheckFunnel from './CheckFunnel.vue'
import CheckProgress from './CheckProgress.vue'
import DuplicateReview from './DuplicateReview.vue'
import MigrationSetup from './MigrationSetup.vue'
import ReadingGroup from './ReadingGroup.vue'

const library = useLibraryStore()
const migration = useMigrationStore()
const { rows, used } = useSourceRows('migration')
onMounted(() => migration.open())
// A changed library has other sources, and its results no longer apply.
watch(
  () => [library.pickerOpen, library.sources.map((source) => source.id).join()],
  () => !library.pickerOpen && migration.open(),
)

const status = computed(() => migration.progress?.status ?? 'idle')
const checking = computed(() => status.value === 'checking')
const hasResults = computed(() => status.value !== 'idle' && status.value !== 'failed')
const paused = computed(() => !!migration.progress?.paused)

/** Results take the setup's place until it is asked for. */
const editing = ref(false)
watch(status, () => (editing.value = false))

type Screen = 'setup' | 'finding' | 'confirming' | 'results'
const screen = computed<Screen>(() => {
  if (!hasResults.value || editing.value) return 'setup'
  if (!checking.value) return 'results'
  return migration.progress?.stage === 'Checking matches completely' ? 'confirming' : 'finding'
})

/** Only confirmed groups can be reviewed while the check runs. */
const groups = computed(() => {
  const all = migration.plan?.groups ?? []
  return checking.value ? all.filter((group) => group.confirmed) : all
})

const ticked = computed(() => rows.value.filter(used).length)
const destination = computed(() => migration.setup?.destination ?? null)
const route = computed(
  () =>
    destination.value &&
    `${formatAmount(ticked.value, 'source')} → ${destinationName(destination.value)}`,
)

const missing = computed(() => {
  if (!destination.value) return 'Choose a destination to check for duplicates.'
  if (!ticked.value) return 'Tick at least one source outside the destination.'
  return null
})

const subtitle = computed(() => {
  const progress = migration.progress
  if (!progress?.live) return ''
  const { items } = progress.live
  return [
    route.value,
    items && formatAmount(items, 'item'),
    `running for ${formatDuration(progress.elapsed)}`,
    'nothing is changed while checking',
  ]
    .filter(Boolean)
    .join(' · ')
})

/** How much more room the move needs than the destination has. */
const short = computed(() => {
  const summary = migration.plan?.summary
  if (!summary || summary.free === null) return 0
  return Math.max(0, summary.toCopy.bytes - summary.free)
})

const totals = computed(() => {
  const summary = migration.plan?.summary
  if (!summary) return []
  const { toCopy, already, avoided, free } = summary
  const room =
    free === null
      ? 'free space at the destination'
      : `free at the destination · ${short.value ? `${formatBytes(short.value)} short` : 'it fits'}`
  return [
    {
      value: formatBytes(toCopy.bytes),
      note: `to copy · ${formatAmount(toCopy.count, 'item')}`,
    },
    { value: formatBytes(already.bytes), note: 'already in the destination' },
    { value: formatBytes(avoided.bytes), note: 'extra copies not sent' },
    {
      value: free === null ? 'Unknown' : formatBytes(free),
      note: room,
      short: short.value > 0,
    },
  ]
})

const notes = computed(() => {
  const summary = migration.plan?.summary
  if (!summary) return []
  const { likely, unchecked, doubtful, kept } = summary
  const same = migration.progress?.sameFile ?? 0
  return [
    likely && `${formatAmount(likely, 'group')} only likely: not read completely`,
    unchecked && `${formatAmount(unchecked, 'item')} could not be read and count as unique`,
    same && `${formatAmount(same, 'address', 'addresses')} led to a file already counted`,
    doubtful && `${formatAmount(doubtful, 'copy', 'copies')} may be one file reached two ways`,
    kept.count && `${formatAmount(kept.count, 'original')} will stay in place`,
  ].filter(Boolean) as string[]
})

const headline = computed(() => {
  const summary = migration.plan?.summary
  if (!summary) return ''
  const text = short.value
    ? `${formatBytes(short.value)} short: free space, change the destination or move less.`
    : [
        formatAmount(groups.value.length, 'group'),
        `${formatBytes(summary.toCopy.bytes)} to copy`,
        summary.offline && `${formatAmount(summary.offline, 'item')} offline, not rechecked`,
      ]
        .filter(Boolean)
        .join(' · ')
  return status.value === 'stopped' ? `Stopped before the end · ${text}` : text
})

const showRenames = ref(false)
const move = computed(() => {
  const bytes = migration.plan?.summary.toCopy.bytes
  return bytes ? `Move ${formatBytes(bytes)}` : 'Move'
})
</script>

<template>
  <div class="flex min-h-0 flex-col">
    <p
      v-if="migration.error || migration.progress?.error"
      role="alert"
      class="mx-4 mt-3 shrink-0 rounded-lg border border-error px-4 py-2 break-words"
    >
      {{ migration.error ?? migration.progress?.error }}
    </p>

    <div
      v-if="screen === 'setup'"
      class="flex min-h-0 grow flex-col gap-4 overflow-y-auto px-8 py-6"
    >
      <header class="shrink-0">
        <h1 class="text-2xl font-medium text-title">Migration</h1>
        <p class="text-muted">
          Preview only: MStudio reads your files. This version copies, moves and deletes nothing.
        </p>
      </header>
      <MigrationSetup class="shrink-0" />
    </div>

    <div
      v-else-if="screen === 'finding'"
      class="flex min-h-0 grow flex-col gap-3.5 overflow-y-auto px-8 pt-6 pb-5"
    >
      <header class="shrink-0">
        <h1 class="text-2xl font-medium text-title">Checking for duplicates</h1>
        <p class="text-muted">{{ subtitle }}</p>
      </header>
      <CheckProgress flow="migration" class="shrink-0" />
      <CheckFunnel flow="migration" />
    </div>

    <div v-else class="flex min-h-0 grow flex-col gap-2.5 px-4 py-3">
      <h1 class="sr-only">Migration</h1>
      <CheckProgress v-if="screen === 'confirming'" flow="migration" class="shrink-0">
        <ReadingGroup flow="migration" />
      </CheckProgress>
      <template v-else>
        <dl v-if="totals.length" class="flex shrink-0 flex-wrap gap-x-10 gap-y-1">
          <div v-for="total in totals" :key="total.note" class="flex flex-col-reverse">
            <dt class="text-xs text-muted">{{ total.note }}</dt>
            <dd class="text-xl font-medium" :class="total.short ? 'text-error' : 'text-title'">
              {{ total.value }}
            </dd>
          </div>
        </dl>
        <ul v-if="notes.length" class="flex shrink-0 flex-wrap gap-x-4 text-xs text-warning">
          <li v-for="note in notes" :key="note">{{ note }}</li>
        </ul>
      </template>
      <div
        v-if="showRenames && migration.plan?.renames.length"
        class="max-h-32 shrink-0 overflow-y-auto rounded-lg border border-line p-3 text-xs"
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
      <DuplicateReview
        v-if="groups.length"
        flow="migration"
        :groups="groups"
        class="grow basis-0"
      />
      <p v-else class="flex grow items-center justify-center text-muted">
        {{
          status === 'done'
            ? 'No duplicates found.'
            : checking
              ? 'Confirmed groups appear here.'
              : 'No duplicates found before the check stopped.'
        }}
      </p>
    </div>

    <ActionFooter v-if="screen === 'setup'">
      {{ missing ?? `${route}. Checking never changes your files.` }}
      <template #actions>
        <ActionButton v-if="editing" icon="eye" kind="ghost" @click="editing = false">
          Back to results
        </ActionButton>
        <ActionButton
          icon="search"
          kind="primary"
          :disabled="!!missing || checking"
          @click="migration.start()"
        >
          Check for duplicates
        </ActionButton>
      </template>
    </ActionFooter>

    <ActionFooter v-else-if="checking">
      <template v-if="screen === 'finding'">
        Files are only read. You can use the rest of MStudio meanwhile.
      </template>
      <span v-else role="status">
        {{ formatAmount(groups.length, 'group') }} confirmed so far. You can review them while the
        check runs.
      </span>
      <template #actions>
        <ActionButton icon="stop" kind="ghost" @click="migration.stop()">Stop</ActionButton>
        <ActionButton :icon="paused ? 'play' : 'pause'" @click="migration.setPaused(!paused)">
          {{ paused ? 'Resume' : 'Pause' }}
        </ActionButton>
        <ActionButton v-if="screen === 'confirming'" icon="transfer" kind="primary" disabled>
          Move
        </ActionButton>
      </template>
    </ActionFooter>

    <ActionFooter v-else>
      <p role="status" class="font-medium" :class="short ? 'text-error' : 'text-title'">
        {{ headline }}
      </p>
      <p class="text-xs">
        <button
          v-if="migration.plan?.summary.renamed"
          type="button"
          class="mr-2 cursor-pointer text-title underline"
          :aria-expanded="showRenames"
          @click="showRenames = !showRenames"
        >
          {{ formatAmount(migration.plan.summary.renamed, 'item') }} would get a number added
        </button>
        <template v-if="status === 'stopped'">
          Check again to continue; what was read is remembered.
        </template>
        <template v-else>Your choices are saved. This version can’t move anything yet.</template>
      </p>
      <template #actions>
        <ActionButton icon="edit" kind="ghost" @click="editing = true">Edit setup</ActionButton>
        <ActionButton icon="sync" @click="migration.start()">Check again</ActionButton>
        <ActionButton
          icon="transfer"
          kind="primary"
          disabled
          title="Moving comes in a later version"
        >
          {{ move }}
        </ActionButton>
      </template>
    </ActionFooter>
  </div>
</template>
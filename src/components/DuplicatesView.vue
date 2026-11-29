<script setup lang="ts">
/** Duplicates: choose where to look, watch the check, then review its groups. */
import { computed, onMounted, ref, watch } from 'vue'

import { formatAmount, formatBytes, formatCount, formatDuration } from '@/library/format'
import { freedBy } from '@/library/keep'
import { useSourceRows } from '@/composables/useSourceRows'
import { useLibraryStore } from '@/stores/library'
import { useDuplicatesStore } from '@/stores/migration'
import { useRemovalStore } from '@/stores/removal'
import ActionButton from './ActionButton.vue'
import ActionFooter from './ActionFooter.vue'
import CheckFunnel from './CheckFunnel.vue'
import CheckProgress from './CheckProgress.vue'
import DuplicateReview from './DuplicateReview.vue'
import DuplicatesSetup from './DuplicatesSetup.vue'
import ReadingGroup from './ReadingGroup.vue'
import RemovalConfirm from './RemovalConfirm.vue'
import RemovalScreen from './RemovalScreen.vue'

const library = useLibraryStore()
const duplicates = useDuplicatesStore()
const { rows, used } = useSourceRows('duplicates')
const removal = useRemovalStore()
onMounted(() => {
  duplicates.open()
  removal.open()
})
/** A removal and its report take the whole screen until they are dismissed. */
const removing = computed(() => !!removal.view && removal.view.status !== 'idle')
// A changed library has other sources, and its results no longer apply.
watch(
  () => [library.pickerOpen, library.sources.map((source) => source.id).join()],
  () => !library.pickerOpen && duplicates.open(),
)

const status = computed(() => duplicates.progress?.status ?? 'idle')
const checking = computed(() => status.value === 'checking')
const hasResults = computed(() => status.value !== 'idle' && status.value !== 'failed')
const paused = computed(() => !!duplicates.progress?.paused)

/** Results take the setup's place until it is asked for. */
const editing = ref(false)
watch(status, () => (editing.value = false))

type Screen = 'setup' | 'finding' | 'confirming' | 'results'
const screen = computed<Screen>(() => {
  if (!hasResults.value || editing.value) return 'setup'
  if (!checking.value) return 'results'
  return duplicates.progress?.stage === 'Checking matches completely' ? 'confirming' : 'finding'
})

/** Only confirmed groups can be reviewed while the check runs. */
const groups = computed(() => {
  const all = duplicates.plan?.groups ?? []
  return checking.value ? all.filter((group) => group.confirmed) : all
})
const freed = computed(() => groups.value.reduce((sum, group) => sum + freedBy(group), 0))

const ticked = computed(() => rows.value.filter(used).length)

const subtitle = computed(() => {
  const progress = duplicates.progress
  if (!progress?.live) return ''
  const { sources, items } = progress.live
  return [
    sources && formatAmount(sources, 'source'),
    items && formatAmount(items, 'item'),
    `running for ${formatDuration(progress.elapsed)}`,
    'nothing is changed while checking',
  ]
    .filter(Boolean)
    .join(' · ')
})

const notes = computed(() => {
  const summary = duplicates.plan?.summary
  if (!summary) return []
  const { likely, unchecked, offline, doubtful } = summary
  const same = duplicates.progress?.sameFile ?? 0
  return [
    likely && `${formatAmount(likely, 'group')} only likely: not read completely`,
    unchecked && `${formatAmount(unchecked, 'item')} could not be read and are not compared`,
    offline && `${formatAmount(offline, 'item')} on offline sources, not rechecked`,
    same && `${formatAmount(same, 'address', 'addresses')} led to a file already counted`,
    doubtful && `${formatAmount(doubtful, 'copy', 'copies')} may be one file reached two ways`,
  ].filter(Boolean) as string[]
})

const headline = computed(() => {
  const found = formatAmount(groups.value.length, 'duplicate group')
  const text = `${found} · ${formatBytes(freed.value)} can be freed`
  return status.value === 'stopped' ? `Stopped before the end · ${text}` : text
})
</script>

<template>
  <RemovalScreen v-if="removing" />
  <div v-else class="flex min-h-0 flex-col">
    <p
      v-if="duplicates.error || duplicates.progress?.error || removal.error"
      role="alert"
      class="mx-4 mt-3 shrink-0 rounded-lg border border-error px-4 py-2 break-words"
    >
      {{ duplicates.error ?? duplicates.progress?.error ?? removal.error }}
    </p>
    <RemovalConfirm
      v-if="removal.preview"
      :preview="removal.preview"
      @cancel="removal.cancel()"
      @confirm="removal.confirm()"
    />

    <div
      v-if="screen === 'setup'"
      class="flex min-h-0 grow flex-col gap-4 overflow-y-auto px-8 py-6"
    >
      <header class="shrink-0">
        <h1 class="text-2xl font-medium text-title">Duplicates</h1>
        <p class="text-muted">
          Choose where to look. MStudio finds exact copies where they are. Nothing is removed until
          you confirm.
        </p>
      </header>
      <DuplicatesSetup class="shrink-0" />
    </div>

    <div
      v-else-if="screen === 'finding'"
      class="flex min-h-0 grow flex-col gap-3.5 overflow-y-auto px-8 pt-6 pb-5"
    >
      <header class="shrink-0">
        <h1 class="text-2xl font-medium text-title">Checking for duplicates</h1>
        <p class="text-muted">{{ subtitle }}</p>
      </header>
      <CheckProgress flow="duplicates" class="shrink-0" />
      <CheckFunnel flow="duplicates" />
    </div>

    <div v-else class="flex min-h-0 grow flex-col gap-2.5 px-4 py-3">
      <h1 class="sr-only">Duplicates</h1>
      <CheckProgress v-if="screen === 'confirming'" flow="duplicates" class="shrink-0">
        <ReadingGroup flow="duplicates" />
      </CheckProgress>
      <ul v-else-if="notes.length" class="flex shrink-0 flex-wrap gap-x-4 text-xs text-warning">
        <li v-for="note in notes" :key="note">{{ note }}</li>
      </ul>
      <DuplicateReview
        v-if="groups.length"
        flow="duplicates"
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
      {{
        ticked
          ? `${formatAmount(ticked, 'source')} ticked. Checking never changes your files.`
          : 'Tick at least one source.'
      }}
      <template #actions>
        <ActionButton v-if="editing" icon="eye" kind="ghost" @click="editing = false">
          Back to results
        </ActionButton>
        <ActionButton
          icon="search"
          kind="primary"
          :disabled="!ticked || checking"
          @click="duplicates.start()"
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
        <ActionButton icon="stop" kind="ghost" @click="duplicates.stop()">Stop</ActionButton>
        <ActionButton :icon="paused ? 'play' : 'pause'" @click="duplicates.setPaused(!paused)">
          {{ paused ? 'Resume' : 'Pause' }}
        </ActionButton>
        <ActionButton v-if="screen === 'confirming'" icon="trash" kind="primary" disabled>
          Review removal
        </ActionButton>
      </template>
    </ActionFooter>

    <ActionFooter v-else>
      <p role="status" class="font-medium text-title">{{ headline }}</p>
      <p class="text-xs">
        <template v-if="status === 'stopped'">
          Check again to continue; what was read is remembered.
        </template>
        <template v-else> Your ticks are saved. Nothing is removed until you confirm. </template>
      </p>
      <template #actions>
        <ActionButton icon="edit" kind="ghost" @click="editing = true">Edit sources</ActionButton>
        <ActionButton icon="sync" @click="duplicates.start()">Check again</ActionButton>
        <ActionButton
          icon="trash"
          kind="primary"
          :disabled="!freed || removal.busy"
          @click="removal.review()"
        >
          Review removal{{ freed ? ` · ${formatBytes(freed)}` : '' }}
        </ActionButton>
      </template>
    </ActionFooter>
  </div>
</template>
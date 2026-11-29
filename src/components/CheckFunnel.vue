<script setup lang="ts">
/**
 * The first steps of a check, shown through the files themselves: how few are
 * left to look at, which are being read and what became of the last ones.
 */
import { computed } from 'vue'

import type { Compared } from '@/library/migration'
import { formatAmount, formatBytes, formatCount } from '@/library/format'
import { iconOf } from '@/library/kind'
import { useSourceLabels } from '@/composables/useSourceLabels'
import type { Flow } from '@/library/migration'
import { useCheckStore } from '@/stores/migration'
import AppIcon from './AppIcon.vue'

const props = defineProps<{ flow: Flow }>()
const store = useCheckStore(props.flow)
const { place } = useSourceLabels(props.flow)

const live = computed(() => store.progress?.live)
const sampling = computed(() => store.progress?.stage === 'Comparing samples')

/** Items whose samples have been compared, or that had to be left out. */
const compared = computed(() => {
  const progress = store.progress
  // Progress counts files; a stream is one item of many files.
  return sampling.value && progress?.total
    ? Math.floor((progress.done / progress.total) * (live.value?.shared ?? 0))
    : 0
})

const tiles = computed(() => {
  const found = live.value
  if (!found) return []
  const known = sampling.value
  const dash = '–'
  return [
    {
      value: found.items ? formatCount(found.items) : dash,
      title: 'items in your sources',
      note: formatAmount(found.sources, 'source'),
    },
    {
      value: known ? formatCount(found.shared) : dash,
      title: 'share a size with another',
      note: known
        ? `${formatCount(found.items - found.shared)} can’t be copies: not read`
        : 'known once all are listed',
    },
    {
      value: known ? formatCount(compared.value) : dash,
      title: 'samples compared',
      note: known ? `${formatCount(found.shared - compared.value)} still to read` : 'not started',
    },
    {
      value: known ? formatCount(found.matched) : dash,
      title: 'have a matching sample',
      note: 'likely copies, not proven yet',
      likely: true,
    },
  ]
})

const where = (source: number | null, folder: string) =>
  [place(source), folder].filter(Boolean).join(' · ')

const OUTCOMES: Record<Compared['outcome'], { text: string; tone: string }> = {
  match: { text: 'Sample matches another file', tone: 'text-accent-light' },
  single: { text: 'No match so far', tone: 'text-muted' },
  remembered: { text: 'Remembered from last check, not read again', tone: 'text-muted' },
  online: { text: 'Online-only file, skipped', tone: 'text-warning' },
  offline: { text: 'Offline and not read before, left out', tone: 'text-warning' },
  unreadable: { text: 'Couldn’t read, left out', tone: 'text-warning' },
}
</script>

<template>
  <div v-if="live" class="flex min-h-0 grow flex-col gap-3.5">
    <ol aria-label="What has been found so far" class="flex shrink-0 items-center gap-2">
      <template v-for="(tile, at) in tiles" :key="tile.title">
        <li v-if="at" aria-hidden="true">
          <AppIcon name="arrow" class="size-5 text-muted" />
        </li>
        <li class="min-w-0 grow basis-0 self-stretch rounded-lg border border-line px-3.5 py-3">
          <p class="text-xl font-medium" :class="tile.likely ? 'text-accent-light' : 'text-title'">
            {{ tile.value }}
          </p>
          <p class="text-xs">{{ tile.title }}</p>
          <p class="text-xs text-muted">{{ tile.note }}</p>
        </li>
      </template>
    </ol>

    <div class="flex min-h-56 grow gap-3">
      <section
        aria-label="Reading now"
        class="flex w-2/5 min-w-0 flex-col gap-1 overflow-y-auto rounded-lg border border-line p-3.5"
      >
        <h2 class="font-medium text-title">Reading now · up to 4 files at a time</h2>
        <p v-if="!live.reading.length" class="text-xs text-muted">
          {{ store.progress?.paused ? 'Paused.' : 'Between files.' }}
        </p>
        <ul class="flex flex-col gap-1">
          <li
            v-for="file in live.reading"
            :key="file.id"
            class="flex items-center gap-2.5 rounded-md bg-field px-2.5 py-2"
          >
            <AppIcon :name="iconOf(file.name)" class="size-5 shrink-0" />
            <div class="min-w-0">
              <p class="truncate font-medium text-title">{{ file.name }}</p>
              <p class="truncate text-xs text-muted" :title="where(file.source, file.folder)">
                {{ where(file.source, file.folder) }} · {{ formatBytes(file.size) }}
              </p>
            </div>
          </li>
        </ul>
      </section>

      <section
        aria-label="Just compared"
        class="flex min-w-0 grow flex-col gap-1 overflow-y-auto rounded-lg border border-line p-3.5"
      >
        <h2 class="font-medium text-title">Just compared · newest first</h2>
        <p v-if="!live.recent.length" class="text-xs text-muted">Nothing yet.</p>
        <ul class="flex flex-col gap-1">
          <li v-for="(file, at) in live.recent" :key="at" class="flex items-center gap-2.5">
            <div class="min-w-0 grow text-xs">
              <p class="truncate font-medium text-title">{{ file.name }}</p>
              <p class="truncate text-muted">{{ where(file.source, file.folder) }}</p>
            </div>
            <span class="shrink-0 text-xs font-medium" :class="OUTCOMES[file.outcome].tone">
              {{ OUTCOMES[file.outcome].text }}
            </span>
          </li>
        </ul>
      </section>
    </div>

    <p class="shrink-0 text-xs text-muted">
      A matching sample is not proof. The last step reads those files completely before they count
      as duplicates.
    </p>
  </div>
</template>
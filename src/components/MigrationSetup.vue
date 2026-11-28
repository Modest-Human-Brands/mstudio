<script setup lang="ts">
import { computed } from 'vue'

import type { SetupSource } from '@/library/migration'
import { formatCount, sourceName } from '@/library/format'
import { useLibraryStore } from '@/stores/library'
import { useMigrationStore } from '@/stores/migration'

const library = useLibraryStore()
const migration = useMigrationStore()

const rows = computed(() =>
  (migration.setup?.sources ?? []).flatMap((choice) => {
    const source = library.sources.find((item) => item.id === choice.id)
    return source ? [{ choice, source }] : []
  }),
)

const ready = computed(
  () =>
    Boolean(migration.setup?.destination) &&
    rows.value.some(({ choice }) => choice.included && !choice.insideDestination),
)

function save(change: (sources: SetupSource[]) => void) {
  const sources = rows.value.map(({ choice }) => ({ ...choice }))
  change(sources)
  return migration.setSources(sources)
}

const include = (at: number, event: Event) =>
  save((sources) => (sources[at]!.included = (event.target as HTMLInputElement).checked))

const move = (at: number, by: number) =>
  save((sources) => sources.splice(at + by, 0, ...sources.splice(at, 1)))

function note({ choice, source }: (typeof rows.value)[number]) {
  if (choice.insideDestination) return 'Inside the destination'
  if (!source.online) return 'Offline'
  if (library.scanning.includes(source.id)) return 'Still scanning'
  return `${formatCount(source.count)} items`
}
</script>

<template>
  <div class="flex flex-col gap-5">
    <section class="flex flex-col gap-2">
      <h2 class="font-medium text-title">Destination</h2>
      <div class="flex items-center gap-3 rounded-lg border border-line py-2 pr-2 pl-4">
        <p class="min-w-0 grow truncate" :class="{ 'text-muted': !migration.setup?.destination }">
          {{ migration.setup?.destination ?? 'A folder on this PC or on a Samba / NAS share' }}
        </p>
        <button
          type="button"
          class="shrink-0 cursor-pointer rounded-lg bg-raised px-4 py-1.5 font-medium text-title hover:bg-field"
          @click="migration.pickDestination()"
        >
          {{ migration.setup?.destination ? 'Change folder…' : 'Choose folder…' }}
        </button>
      </div>
    </section>

    <section class="flex flex-col gap-2">
      <h2 class="font-medium text-title">Sources, most preferred first</h2>
      <p class="text-xs text-muted">
        When sources hold the same file, the copy from the higher one is suggested.
      </p>
      <ol class="flex flex-col divide-y divide-line rounded-lg border border-line">
        <li
          v-for="(row, at) in rows"
          :key="row.source.id"
          class="flex items-center gap-3 px-3 py-2"
        >
          <label class="flex min-w-0 grow cursor-pointer items-center gap-3">
            <input
              type="checkbox"
              class="accent-accent"
              :checked="row.choice.included && !row.choice.insideDestination"
              :disabled="row.choice.insideDestination"
              @change="include(at, $event)"
            />
            <span class="min-w-0">
              <span class="block truncate font-medium text-title">
                {{ sourceName(row.source) }}
              </span>
              <span class="block truncate text-xs text-muted">{{ row.source.path }}</span>
            </span>
          </label>
          <span class="shrink-0 text-xs text-muted">{{ note(row) }}</span>
          <button
            type="button"
            class="shrink-0 cursor-pointer rounded px-2 text-muted hover:text-title disabled:cursor-default disabled:opacity-30"
            :aria-label="`Move ${sourceName(row.source)} up`"
            :disabled="at === 0"
            @click="move(at, -1)"
          >
            ↑
          </button>
          <button
            type="button"
            class="shrink-0 cursor-pointer rounded px-2 text-muted hover:text-title disabled:cursor-default disabled:opacity-30"
            :aria-label="`Move ${sourceName(row.source)} down`"
            :disabled="at === rows.length - 1"
            @click="move(at, 1)"
          >
            ↓
          </button>
        </li>
      </ol>
    </section>

    <button
      type="button"
      class="self-start rounded-lg bg-accent px-5 py-2 font-medium text-title enabled:cursor-pointer disabled:opacity-40"
      :disabled="!ready"
      @click="migration.start()"
    >
      Check for duplicates
    </button>
  </div>
</template>
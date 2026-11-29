<script setup lang="ts">
/**
 * The sources on the left and the button that checks for duplicates. A migration
 * has its destination on the right; Duplicates has what happens next.
 */
import { computed, nextTick, ref, useTemplateRef } from 'vue'
import { useSortable } from '@vueuse/integrations/useSortable'

import type { Flow, SetupSource } from '@/library/migration'
import { formatBytes, formatCount, sourceName } from '@/library/format'
import { useLibraryStore } from '@/stores/library'
import { useCheckStore } from '@/stores/migration'
import AppIcon from './AppIcon.vue'
import DestinationPicker from './DestinationPicker.vue'

const props = defineProps<{ flow: Flow }>()
const removing = computed(() => props.flow === 'duplicates')

const library = useLibraryStore()
const store = useCheckStore(props.flow)

const rows = computed(() =>
  (store.setup?.sources ?? []).flatMap((choice) => {
    const source = library.sources.find((item) => item.id === choice.id)
    return source ? [{ choice, source }] : []
  }),
)

const status = computed(() => store.progress?.status ?? 'idle')
/** Changing a choice would end a running check. */
const checking = computed(() => status.value === 'checking')

const used = ({ choice }: (typeof rows.value)[number]) =>
  choice.included && !choice.insideDestination

const missing = computed(() => {
  if (removing.value) return rows.value.some(used) ? null : 'Tick at least one source.'
  if (!store.setup?.destination) return 'Choose a destination to check for duplicates.'
  if (!rows.value.some(used)) return 'Tick at least one source outside the destination.'
  return null
})

/** The sources in order. Dragging one sets this. */
const order = computed({
  get: () => rows.value.map(({ choice }) => choice),
  set: (sources: SetupSource[]) => void store.setSources(sources),
})

const list = useTemplateRef<HTMLElement>('list')
// Tauri takes the browser's own drag and drop, so the pointer is followed.
useSortable(list, order, { handle: '.grip', animation: 150, forceFallback: true })

async function move(at: number, by: number, event: KeyboardEvent) {
  const to = at + by
  if (to < 0 || to >= order.value.length) return
  const sources = [...order.value]
  sources.splice(to, 0, ...sources.splice(at, 1))
  const grip = event.target as HTMLElement
  const saved = store.setSources(sources)
  await nextTick()
  grip.focus()
  await saved
}

function include(at: number, event: Event) {
  const included = (event.target as HTMLInputElement).checked
  return store.setSources(
    order.value.map((source, index) => (index === at ? { ...source, included } : source)),
  )
}

const sizes = computed(() => {
  const found = new Map<number, number>()
  for (const item of library.media) {
    found.set(item.source, (found.get(item.source) ?? 0) + item.size)
  }
  return found
})

const ordinal = new Intl.PluralRules('en-US', { type: 'ordinal' })
const SUFFIXES: Partial<Record<Intl.LDMLPluralRule, string>> = {
  one: 'st',
  two: 'nd',
  few: 'rd',
}
const rank = (at: number) => `${at + 1}${SUFFIXES[ordinal.select(at + 1)] ?? 'th'}`

function note({ choice, source }: (typeof rows.value)[number]) {
  if (choice.insideDestination) return 'Inside the destination'
  if (!source.online) return removing.value ? 'Offline · not rechecked' : 'Offline'
  if (library.scanning.includes(source.id)) return 'Still scanning'
  const size = sizes.value.get(source.id)
  return `${formatCount(source.count)} items${size ? ` · ${formatBytes(size)}` : ''}`
}

/* The lines are drawn to the boxes, so their sizes are fixed, in pixels. */
const ROW = 56
const GAP = 8
const JOIN = 64
const listHeight = computed(() => Math.max(0, rows.value.length * (ROW + GAP) - GAP))
const height = computed(() => Math.max(listHeight.value, 128))
const lineStart = (at: number) => (height.value - listHeight.value) / 2 + at * (ROW + GAP) + ROW / 2

const percent = computed(() => {
  const progress = store.progress
  return progress?.total ? Math.min(100, Math.floor((progress.done / progress.total) * 100)) : null
})

const groups = computed(() => {
  const summary = store.plan?.summary
  return summary ? summary.confirmed + summary.likely : null
})

const circle = computed(() => {
  if (checking.value) {
    const note = store.progress?.paused ? 'Paused' : 'Checking'
    const value = percent.value === null ? '…' : `${percent.value}%`
    return { value, note, action: '', label: `${note} for duplicates, ${value}` }
  }
  if ((status.value === 'done' || status.value === 'stopped') && groups.value !== null) {
    const value = formatCount(groups.value)
    const note = groups.value === 1 ? 'duplicate group' : 'duplicate groups'
    return { value, note, action: 'Check again', label: `${value} ${note}. Check again` }
  }
  return { value: 'Check', note: 'for duplicates', action: '', label: 'Check for duplicates' }
})

/** The length of the ring around the circle. */
const RING = 2 * Math.PI * 54

const choosing = ref(false)

const box = 'rounded-lg border bg-raised'
</script>

<template>
  <section
    :aria-label="removing ? 'Sources' : 'Sources and destination'"
    class="flex flex-col gap-2"
  >
    <div class="grid grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)] items-center gap-y-2">
      <h2 class="font-medium text-title">Sources, most preferred first</h2>
      <span />
      <h2 class="font-medium text-title">{{ removing ? '' : 'Destination' }}</h2>

      <ol ref="list" class="flex flex-col gap-2">
        <li
          v-for="(row, at) in rows"
          :key="row.source.id"
          :class="[box, 'flex h-14 shrink-0 items-center gap-1 border-line pr-3']"
        >
          <button
            type="button"
            class="grip flex h-full w-8 shrink-0 cursor-grab touch-none items-center justify-center rounded-l-lg text-muted hover:text-title active:cursor-grabbing"
            :aria-label="`Reorder ${sourceName(row.source)}`"
            title="Drag, or press the up and down arrow keys"
            @keydown.up.prevent="move(at, -1, $event)"
            @keydown.down.prevent="move(at, 1, $event)"
          >
            <svg viewBox="0 0 8 14" class="h-3.5 w-2" fill="currentColor" aria-hidden="true">
              <path d="M1 1h2v2H1zM5 1h2v2H5zM1 6h2v2H1zM5 6h2v2H5zM1 11h2v2H1zM5 11h2v2H5z" />
            </svg>
          </button>
          <label
            class="flex min-w-0 grow cursor-pointer items-center gap-3 has-disabled:cursor-default"
            :title="row.source.path"
          >
            <input
              type="checkbox"
              class="shrink-0 accent-accent"
              :checked="used(row)"
              :disabled="checking || row.choice.insideDestination"
              @change="include(at, $event)"
            />
            <span class="min-w-0" :class="{ 'opacity-60': !used(row) }">
              <span class="block truncate font-medium text-title">
                {{ sourceName(row.source) }}
              </span>
              <span class="block truncate text-xs text-muted">
                <span :class="{ 'text-warning': !row.source.online }">{{ note(row) }}</span>
                · {{ row.source.path }}
              </span>
            </span>
          </label>
          <span class="shrink-0 text-xs text-muted">{{ rank(at) }}</span>
        </li>
      </ol>

      <div class="flex items-center">
        <svg
          :viewBox="`0 0 ${JOIN} ${height}`"
          :width="JOIN"
          :height="height"
          class="shrink-0 text-muted"
          aria-hidden="true"
        >
          <line
            v-for="(row, at) in rows"
            :key="row.source.id"
            x1="0"
            :y1="lineStart(at)"
            :x2="JOIN"
            :y2="height / 2"
            stroke="currentColor"
            stroke-width="1.5"
            :stroke-dasharray="used(row) ? undefined : '4 4'"
            :opacity="used(row) ? 1 : 0.4"
          />
        </svg>
        <button
          type="button"
          class="relative flex size-28 shrink-0 flex-col items-center justify-center rounded-full border-2 border-accent bg-accent/25 px-2 text-center text-title enabled:cursor-pointer enabled:hover:bg-accent/50"
          :class="{ 'disabled:opacity-40': !checking }"
          :disabled="checking || Boolean(missing)"
          :aria-label="circle.label"
          @click="store.start()"
        >
          <svg
            v-if="checking"
            viewBox="0 0 112 112"
            class="pointer-events-none absolute -inset-0.5 -rotate-90 text-title"
            aria-hidden="true"
          >
            <circle
              cx="56"
              cy="56"
              r="54"
              fill="none"
              stroke="currentColor"
              stroke-width="3"
              :stroke-dasharray="`${(RING * (percent ?? 0)) / 100} ${RING}`"
            />
          </svg>
          <span class="max-w-full truncate text-xl font-semibold">{{ circle.value }}</span>
          <span class="text-xs/4">{{ circle.note }}</span>
          <span v-if="circle.action" class="mt-0.5 text-xs/4 text-muted">{{ circle.action }}</span>
        </button>
        <span v-if="!removing" class="h-px w-8 shrink-0 bg-muted" aria-hidden="true" />
      </div>

      <ol v-if="removing" class="flex list-inside list-decimal flex-col gap-3 pl-6 text-title">
        <li>Check: reads files, changes nothing</li>
        <li>Review: see each group of copies</li>
        <li class="text-muted">Remove: coming in a later version</li>
      </ol>
      <button
        v-else
        type="button"
        :class="[
          box,
          'flex min-h-28 w-full min-w-0 flex-col items-center justify-center gap-1 p-3 text-center enabled:cursor-pointer enabled:hover:bg-field',
          store.setup?.destination ? 'border-accent' : 'border-dashed border-muted',
        ]"
        :disabled="checking"
        :title="store.setup?.destination ?? undefined"
        @click="choosing = true"
      >
        <AppIcon name="server" class="size-6 text-title" />
        <template v-if="store.setup?.destination">
          <span class="line-clamp-2 max-w-full font-medium break-all text-title">
            {{ store.setup.destination }}
          </span>
          <span class="text-xs text-muted">Change destination</span>
        </template>
        <template v-else>
          <span class="font-medium text-title">Choose destination</span>
          <span class="text-xs text-muted">A drive, a NAS share or a folder</span>
        </template>
      </button>

      <button
        type="button"
        class="h-10 cursor-pointer rounded-lg border border-dashed border-line font-medium text-muted enabled:hover:bg-field enabled:hover:text-title disabled:cursor-default disabled:opacity-40"
        :disabled="checking"
        @click="library.pickerOpen = true"
      >
        + Add source
      </button>
    </div>

    <p class="text-xs text-muted">
      {{
        missing ??
        (removing
          ? 'The higher source decides which copy is suggested to keep. Drag a source, or select its grip and press the up or down arrow.'
          : 'When sources hold the same file, the copy from the higher one is suggested.')
      }}
    </p>

    <DestinationPicker v-if="choosing" @close="choosing = false" />
  </section>
</template>
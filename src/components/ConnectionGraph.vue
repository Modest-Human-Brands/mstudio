<script setup lang="ts">
/** One direct path from this computer to each source, as in Figma. */
import { computed, useTemplateRef } from 'vue'
import { useElementSize } from '@vueuse/core'

import type { Source } from '@/library/api'
import { formatLatency, formatSpeed, KINDS, stateOf, type State } from '@/library/connections'
import { formatAmount, sourceName } from '@/library/format'
import { useConnectionsStore } from '@/stores/connections'
import AppIcon from './AppIcon.vue'

const props = defineProps<{ sources: Source[] }>()
const store = useConnectionsStore()

const ROW = 118
const NODE = 200
const NODE_HEIGHT = 64
const EDGE = 24
/** Where the paths leave "This PC". */
const START = 136
/** From there to where a path runs level. */
const BEND = 78

const root = useTemplateRef('root')
const { width: measured } = useElementSize(root)
const width = computed(() => Math.max(492, measured.value))
/** A wide screen also shows what the sources add up to. */
const wide = computed(() => width.value >= 860)
const nodeLeft = computed(() => (wide.value ? width.value - 360 - NODE : width.value - EDGE - NODE))
/** Without room side by side, a path's numbers are stacked. */
const stacked = computed(() => nodeLeft.value - START - BEND < 270)
const height = computed(() => props.sources.length * ROW + 24)
const middle = computed(() => (props.sources.length * ROW) / 2 + 3)
const libraryLeft = computed(() => width.value - EDGE - 168)

const SUBTITLES: Record<State, string | null> = {
  online: null,
  'sign-in': 'Needs sign-in',
  offline: 'Offline · no path',
}

const rows = computed(() =>
  props.sources.map((source, index) => {
    const state = stateOf(source)
    const connection = store.connections.get(source.id)
    const kind = KINDS[connection?.kind ?? 'folder']
    const y = index * ROW + 62
    const bend = START + BEND
    const path = `M${START} ${middle.value}C${START + 39} ${middle.value} ${START + 39} ${y} ${bend} ${y}H${nodeLeft.value}`
    const from = nodeLeft.value + NODE
    const half = (libraryLeft.value - from) / 2
    const joined = `M${from} ${y}C${from + half} ${y} ${from + half} ${middle.value} ${libraryLeft.value} ${middle.value}`
    return {
      source,
      state,
      y,
      path,
      joined,
      test: connection?.test,
      icon: state === 'sign-in' ? ('key' as const) : kind.icon,
      subtitle: SUBTITLES[state] ?? kind.name,
    }
  }),
)

function choose(id: number) {
  store.selected = store.selected === id ? null : id
}
</script>

<template>
  <div
    ref="root"
    class="overflow-auto bg-[radial-gradient(var(--color-line)_1px,transparent_1px)] bg-size-[20px_20px]"
    @click.self="store.selected = null"
  >
    <div
      class="relative"
      :style="{ width: `${width}px`, height: `${height}px` }"
      @click.self="store.selected = null"
    >
      <svg
        :width="width"
        :height="height"
        fill="none"
        class="pointer-events-none absolute inset-0"
        aria-hidden="true"
      >
        <template v-for="row in rows" :key="row.source.id">
          <path
            :d="row.path"
            :class="[
              store.selected === row.source.id ? 'stroke-accent' : 'stroke-thumb-hover/60',
              row.state === 'sign-in' && store.selected !== row.source.id ? 'opacity-35' : '',
            ]"
            :stroke-dasharray="row.state === 'offline' ? '2 5' : undefined"
            stroke-width="1.5"
          />
          <path
            v-if="wide && row.state === 'online'"
            :d="row.joined"
            class="stroke-success"
            stroke-dasharray="4 5"
            stroke-width="1.5"
          />
        </template>
      </svg>

      <p
        class="absolute flex h-9.5 items-center gap-2 rounded-full border border-line bg-raised px-3.5 font-medium text-title"
        :style="{ left: `${EDGE}px`, top: `${middle - 19}px` }"
      >
        <span class="size-2 rounded-full bg-success" /> This PC
      </p>

      <template v-for="row in rows" :key="row.source.id">
        <p
          v-if="row.state === 'online'"
          class="pointer-events-none absolute flex -translate-y-1/2 gap-x-4 bg-canvas px-2.5 py-1 whitespace-nowrap"
          :class="{ 'flex-col': stacked }"
          :style="{ left: `${START + BEND}px`, top: `${row.y}px` }"
        >
          <span v-if="row.test">
            <span class="mr-2 text-xs text-muted">Latency</span>
            <span class="font-medium text-title">{{ formatLatency(row.test.latencyMs) }}</span>
          </span>
          <span>
            <span class="mr-2 text-xs text-muted">Speed</span>
            <span class="font-medium text-title">
              {{ store.testing === row.source.id ? 'Measuring…' : formatSpeed(row.test) }}
            </span>
          </span>
        </p>
        <button
          type="button"
          class="absolute flex cursor-pointer items-center gap-3 rounded-2xl border bg-raised px-3 text-left"
          :class="store.selected === row.source.id ? 'border-2 border-accent' : 'border-line'"
          :style="{
            left: `${nodeLeft}px`,
            top: `${row.y - NODE_HEIGHT / 2}px`,
            width: `${NODE}px`,
            height: `${NODE_HEIGHT}px`,
          }"
          :aria-pressed="store.selected === row.source.id"
          :title="row.source.path"
          @click="choose(row.source.id)"
        >
          <span class="flex size-10 shrink-0 items-center justify-center rounded-lg bg-field">
            <AppIcon :name="row.icon" class="size-5 text-title" />
          </span>
          <span class="min-w-0">
            <span class="block truncate font-medium text-title">{{ sourceName(row.source) }}</span>
            <span class="block truncate text-xs text-muted">{{ row.subtitle }}</span>
          </span>
        </button>
      </template>

      <p
        v-if="wide"
        class="absolute flex h-10 w-42 items-center gap-2 rounded-full border border-line bg-raised pr-2 pl-3.5 font-medium whitespace-nowrap text-title"
        :style="{ left: `${libraryLeft}px`, top: `${middle - 20}px` }"
      >
        <span class="size-2 shrink-0 rounded-full bg-success" /> Library
        <span class="ml-auto rounded-full bg-field px-2 py-0.5 text-xs text-muted">
          {{ formatAmount(sources.length, 'source') }}
        </span>
      </p>
    </div>
  </div>
</template>
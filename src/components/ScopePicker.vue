<script setup lang="ts">
import { computed, onMounted, ref, shallowRef, useTemplateRef } from 'vue'
import { onKeyStroke, useEventListener } from '@vueuse/core'

import * as api from '@/library/api'
import { formatBytes } from '@/library/format'
import { canTick, includedIn, removals, startsTicked, summary } from '@/library/scope'
import { useLibraryStore } from '@/stores/library'
import AppIcon from './AppIcon.vue'
import ServerDialog from './ServerDialog.vue'

const props = defineProps<{ mode: 'first' | 'edit' }>()
const emit = defineEmits<{ cancel: [] }>()

const library = useLibraryStore()
const locations = shallowRef<api.Location[] | null>(null)
const ticked = ref(new Set<string>())
const busy = ref(false)
const error = ref<string | null>(null)
const connecting = ref(false)

/** Locations already offered, so a reload keeps the user's ticks. */
const seen = new Set<string>()
let latest = 0

async function load() {
  const request = ++latest
  try {
    const found = await api.getLocations()
    if (request !== latest) return
    for (const location of found) {
      if (seen.has(location.id)) continue
      seen.add(location.id)
      if (startsTicked(location, props.mode === 'first')) ticked.value.add(location.id)
    }
    // A drive that was unplugged is no longer ticked.
    const offered = new Set(found.map((location) => location.id))
    for (const id of ticked.value) if (!offered.has(id)) ticked.value.delete(id)
    for (const id of seen) if (!offered.has(id)) seen.delete(id)
    locations.value = found
  } catch (reason) {
    error.value = String(reason)
  }
}

const titles = {
  internal: 'Internal drives',
  external: 'External drives and cards',
  network: 'Network storage (NAS)',
  folder: 'Folders',
}
const hints: Partial<Record<api.Location['group'], string>> = {
  external: 'No external drive or card is connected.',
  network: 'No server is added and no network drive is mapped.',
}
const actions: Partial<Record<api.Location['group'], { label: string; run: () => unknown }>> = {
  network: { label: '+ Connect to a server', run: () => (connecting.value = true) },
  folder: { label: '+ Add folder', run: addFolder },
}

const groups = computed(() => {
  const all = locations.value ?? []
  const hasDrives = all.some(
    (location) => location.group === 'internal' || location.group === 'external',
  )
  return (Object.keys(titles) as api.Location['group'][])
    .map((id) => ({ id, rows: all.filter((location) => location.group === id) }))
    .filter(({ id, rows }) => rows.length || actions[id] || (hasDrives && hints[id]))
})

const removed = computed(() => removals(locations.value ?? [], ticked.value))
const canConfirm = computed(
  () =>
    !busy.value && (ticked.value.size > 0 || (props.mode === 'edit' && removed.value.length > 0)),
)

function icon(location: api.Location) {
  if (location.group === 'folder') return 'folder'
  if (location.group === 'network') return 'server'
  return location.removable ? 'camera' : 'server'
}

function detail(location: api.Location) {
  const parent = includedIn(location, ticked.value)
  if (!parent) return location.detail
  const name = locations.value?.find((other) => other.id === parent)?.name
  return `${location.detail} · included in ${name}`
}

function toggle(id: string) {
  if (!ticked.value.delete(id)) ticked.value.add(id)
}

async function addFolder() {
  error.value = null
  try {
    const path = await api.pickFolder()
    if (path !== null) await tick([path])
  } catch (reason) {
    error.value = String(reason)
  }
}

/** Reloads the list and ticks what was just added. */
async function tick(paths: string[]) {
  await load()
  for (const path of paths) {
    const added = locations.value?.find((other) => other.path === path && other.available)
    if (added) ticked.value.add(added.id)
  }
}

function addShares(paths: string[]) {
  connecting.value = false
  return tick(paths)
}

async function confirm() {
  busy.value = true
  error.value = null
  try {
    await library.startScan([...ticked.value])
  } catch (reason) {
    error.value = String(reason)
    await load()
  } finally {
    busy.value = false
  }
}

const root = useTemplateRef('root')

onKeyStroke('Escape', () => {
  if (props.mode === 'edit' && !connecting.value) emit('cancel')
})

// Picks up a card or drive connected while the user was elsewhere.
useEventListener(window, 'focus', load)

onMounted(() => {
  root.value?.focus()
  return load()
})

const button = 'cursor-pointer rounded-lg px-4 py-2 font-medium disabled:cursor-default'
</script>

<template>
  <div ref="root" tabindex="-1" class="flex min-h-0 flex-col gap-4 outline-none">
    <header class="flex flex-col gap-1">
      <h1 class="text-xl/7 font-medium text-title">Choose what MStudio scans</h1>
      <p class="text-muted">
        Nothing is scanned until you confirm. Your files are never moved or changed.
      </p>
    </header>

    <div class="min-h-0 overflow-y-auto rounded-xl border border-line bg-raised p-2">
      <p v-if="!locations" class="px-3 py-2 text-muted">Looking for drives…</p>
      <template v-else>
        <fieldset v-for="group in groups" :key="group.id" class="flex flex-col gap-0.5">
          <legend class="w-full px-3 pt-2 pb-1 text-xs text-muted">{{ titles[group.id] }}</legend>

          <label
            v-for="location in group.rows"
            :key="location.id"
            class="flex h-12 shrink-0 cursor-pointer items-center gap-3 rounded-lg border px-3 has-disabled:cursor-default has-disabled:opacity-60 has-focus-visible:outline-2 has-focus-visible:outline-accent"
            :class="
              ticked.has(location.id)
                ? 'border-accent bg-accent/25'
                : 'border-transparent hover:bg-field'
            "
            :title="location.path"
          >
            <input
              type="checkbox"
              class="sr-only"
              :checked="ticked.has(location.id)"
              :disabled="!canTick(location)"
              @change="toggle(location.id)"
            />
            <span
              class="flex size-5 shrink-0 items-center justify-center rounded-md border"
              :class="ticked.has(location.id) ? 'border-accent bg-accent' : 'border-line bg-field'"
              aria-hidden="true"
            >
              <svg
                v-if="ticked.has(location.id)"
                viewBox="0 0 14 14"
                class="size-3.5"
                fill="none"
                stroke="white"
                stroke-width="1.8"
                stroke-linecap="round"
                stroke-linejoin="round"
              >
                <path d="M3.5 7.2L6 9.6L10.5 4.4" />
              </svg>
            </span>
            <AppIcon :name="icon(location)" class="size-5 shrink-0 text-title" />
            <span class="flex min-w-0 grow flex-col">
              <span class="truncate font-medium">{{ location.name }}</span>
              <span class="truncate text-xs text-muted">{{ detail(location) }}</span>
            </span>
            <span v-if="location.used !== null" class="shrink-0 text-xs text-muted">
              {{ formatBytes(location.used) }} used
            </span>
          </label>

          <p v-if="!group.rows.length && hints[group.id]" class="px-3 py-1 text-xs text-muted">
            {{ hints[group.id] }}
          </p>
          <button
            v-if="actions[group.id]"
            type="button"
            :class="[button, 'self-start text-muted hover:bg-field hover:text-title']"
            @click="actions[group.id]!.run()"
          >
            {{ actions[group.id]!.label }}
          </button>
        </fieldset>
      </template>
    </div>

    <p v-if="error" role="alert" class="rounded-lg border border-error px-4 py-2 break-words">
      {{ error }}
    </p>
    <p v-if="mode === 'edit' && removed.length" class="text-xs text-warning">
      Will be removed from the library: {{ removed.map((location) => location.name).join(', ') }}.
      Your files stay where they are.
    </p>

    <footer class="flex shrink-0 items-center gap-2">
      <span class="min-w-0 grow text-xs text-muted">
        {{ summary(locations ?? [], ticked) }}
      </span>
      <button
        type="button"
        :class="[button, 'text-muted hover:bg-field hover:text-title']"
        @click="$emit('cancel')"
      >
        {{ mode === 'first' ? 'Scan later' : 'Cancel' }}
      </button>
      <button
        type="button"
        :class="[button, 'bg-title text-canvas hover:bg-body disabled:opacity-40']"
        :disabled="!canConfirm"
        @click="confirm"
      >
        {{ mode === 'first' ? 'Start scan' : 'Save and rescan' }}
      </button>
    </footer>

    <ServerDialog v-if="connecting" @close="connecting = false" @added="addShares" />
  </div>
</template>
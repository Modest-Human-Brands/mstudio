<script setup lang="ts">
import { computed, onMounted, ref, shallowRef, useTemplateRef } from 'vue'
import { onKeyStroke, useEventListener } from '@vueuse/core'

import * as api from '@/library/api'
import { canTick, includedIn, removals, startsTicked, summary } from '@/library/scope'
import { useLibraryStore } from '@/stores/library'
import LocationList from './LocationList.vue'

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

const removed = computed(() => removals(locations.value ?? [], ticked.value))
const canConfirm = computed(
  () =>
    !busy.value && (ticked.value.size > 0 || (props.mode === 'edit' && removed.value.length > 0)),
)

function detail(location: api.Location) {
  const parent = includedIn(location, ticked.value)
  if (!parent) return location.detail
  const name = locations.value?.find((other) => other.id === parent)?.name
  return `${location.detail} · included in ${name}`
}

function toggle(id: string) {
  if (!ticked.value.delete(id)) ticked.value.add(id)
}

/** Reloads the list and ticks what was just added. */
async function tick(paths: string[]) {
  await load()
  for (const path of paths) {
    const added = locations.value?.find((other) => other.path === path && other.available)
    if (added) ticked.value.add(added.id)
  }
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

    <LocationList
      v-model:connecting="connecting"
      :locations="locations"
      :selected="(location) => ticked.has(location.id)"
      :disabled="(location) => !canTick(location)"
      :detail="detail"
      @pick="toggle"
      @added="tick"
      @error="error = $event"
    />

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
  </div>
</template>
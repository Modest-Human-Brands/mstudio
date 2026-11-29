<script setup lang="ts">
/** Chooses the migration's destination from the same list as the scan picker. */
import { onMounted, ref, shallowRef, useTemplateRef } from 'vue'
import { onKeyStroke, useEventListener } from '@vueuse/core'

import * as api from '@/library/api'
import { useMigrationStore } from '@/stores/migration'
import LocationList from './LocationList.vue'

const emit = defineEmits<{ close: [] }>()

const migration = useMigrationStore()
const locations = shallowRef<api.Location[] | null>(null)
const chosen = ref<string | null>(null)
const busy = ref(false)
const error = ref<string | null>(null)
const connecting = ref(false)

const samePath = (location: api.Location, path: string) =>
  location.path.toLowerCase() === path.toLowerCase()

let latest = 0

async function load() {
  const request = ++latest
  try {
    const found = await api.getLocations()
    if (request !== latest) return
    // The saved destination starts chosen.
    if (!locations.value) {
      const saved = migration.setup?.destination
      const current = saved ? found.find((item) => item.available && samePath(item, saved)) : null
      chosen.value = current?.id ?? null
    }
    if (!found.some((item) => item.id === chosen.value && item.available)) chosen.value = null
    locations.value = found
  } catch (reason) {
    error.value = String(reason)
  }
}

/** Reloads the list and chooses what was just added. */
async function choose(paths: string[]) {
  await load()
  const added = locations.value?.find(
    (item) => item.available && paths.some((path) => samePath(item, path)),
  )
  if (added) chosen.value = added.id
}

async function confirm() {
  if (!chosen.value) return
  busy.value = true
  error.value = null
  try {
    await migration.setDestination(chosen.value)
    emit('close')
  } catch (reason) {
    error.value = String(reason)
    await load()
  } finally {
    busy.value = false
  }
}

const root = useTemplateRef('root')

onKeyStroke('Escape', () => {
  if (!connecting.value) emit('close')
})

useEventListener(window, 'focus', load)

onMounted(() => {
  root.value?.focus()
  return load()
})

const button = 'cursor-pointer rounded-lg px-4 py-2 font-medium disabled:cursor-default'
</script>

<template>
  <div class="fixed inset-0 z-10 flex items-center justify-center bg-black/60 p-6">
    <div
      ref="root"
      role="dialog"
      aria-modal="true"
      aria-label="Choose the destination"
      tabindex="-1"
      class="flex max-h-full w-172 flex-col gap-4 rounded-2xl border border-line bg-raised p-6 outline-none"
    >
      <header class="flex flex-col gap-1">
        <h2 class="text-xl/7 font-medium text-title">Choose the destination</h2>
        <p class="text-muted">
          A drive or share means its top level. Use “Add folder” to choose a folder inside one.
        </p>
      </header>

      <LocationList
        v-model:connecting="connecting"
        single
        :locations="locations"
        :selected="(location) => location.id === chosen"
        :disabled="(location) => !location.available"
        :detail="(location) => location.detail"
        @pick="chosen = $event"
        @added="choose"
        @error="error = $event"
      />

      <p v-if="error" role="alert" class="rounded-lg border border-error px-4 py-2 break-words">
        {{ error }}
      </p>

      <footer class="flex shrink-0 justify-end gap-2">
        <button
          type="button"
          :class="[button, 'text-muted hover:bg-field hover:text-title']"
          @click="emit('close')"
        >
          Cancel
        </button>
        <button
          type="button"
          :class="[button, 'bg-title text-canvas hover:bg-body disabled:opacity-40']"
          :disabled="busy || !chosen"
          @click="confirm"
        >
          Use as destination
        </button>
      </footer>
    </div>
  </div>
</template>
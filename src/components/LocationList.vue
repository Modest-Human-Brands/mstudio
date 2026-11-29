<script setup lang="ts">
/** The offered drives, shares and folders, in their groups. */
import { computed } from 'vue'

import * as api from '@/library/api'
import { formatBytes } from '@/library/format'
import AppIcon from './AppIcon.vue'
import type { IconName } from './icons'
import ServerDialog from './ServerDialog.vue'

const props = defineProps<{
  locations: api.Location[] | null
  /** One location can be chosen, rather than several. */
  single?: boolean
  selected: (location: api.Location) => boolean
  disabled: (location: api.Location) => boolean
  detail: (location: api.Location) => string
}>()
const emit = defineEmits<{
  pick: [id: string]
  /** Folders or shares the user has just added to the list. */
  added: [paths: string[]]
  error: [message: string | null]
}>()
const connecting = defineModel<boolean>('connecting', { default: false })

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
type Action = { icon: IconName; label: string; run: () => unknown }
const actions: Partial<Record<api.Location['group'], Action>> = {
  network: { icon: 'server', label: 'Connect to a server', run: () => (connecting.value = true) },
  folder: { icon: 'plus', label: 'Add folder', run: addFolder },
}

const groups = computed(() => {
  const all = props.locations ?? []
  const hasDrives = all.some(
    (location) => location.group === 'internal' || location.group === 'external',
  )
  return (Object.keys(titles) as api.Location['group'][])
    .map((id) => ({ id, rows: all.filter((location) => location.group === id) }))
    .filter(({ id, rows }) => rows.length || actions[id] || (hasDrives && hints[id]))
})

function icon(location: api.Location) {
  if (location.group === 'folder') return 'folder'
  if (location.group === 'network') return 'server'
  return location.removable ? 'camera' : 'server'
}

async function addFolder() {
  emit('error', null)
  try {
    const path = await api.pickFolder()
    if (path !== null) emit('added', [path])
  } catch (reason) {
    emit('error', String(reason))
  }
}

function addShares(paths: string[]) {
  connecting.value = false
  emit('added', paths)
}
</script>

<template>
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
            selected(location) ? 'border-accent bg-accent/25' : 'border-transparent hover:bg-field'
          "
          :title="location.path"
        >
          <input
            :type="single ? 'radio' : 'checkbox'"
            :name="single ? 'location' : undefined"
            class="sr-only"
            :checked="selected(location)"
            :disabled="disabled(location)"
            @change="emit('pick', location.id)"
          />
          <span
            class="flex size-5 shrink-0 items-center justify-center border"
            :class="[
              single ? 'rounded-full' : 'rounded-md',
              selected(location) ? 'border-accent bg-accent' : 'border-line bg-field',
            ]"
            aria-hidden="true"
          >
            <svg
              v-if="selected(location)"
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
          class="flex cursor-pointer items-center gap-2 self-start rounded-lg px-4 py-2 font-medium text-muted hover:bg-field hover:text-title"
          @click="actions[group.id]!.run()"
        >
          <AppIcon :name="actions[group.id]!.icon" class="size-4 shrink-0" />
          {{ actions[group.id]!.label }}
        </button>
      </fieldset>
    </template>

    <ServerDialog v-if="connecting" @close="connecting = false" @added="addShares" />
  </div>
</template>
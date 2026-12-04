<script setup lang="ts">
import { computed, ref } from 'vue'

import type { Login, Source } from '@/library/api'
import { formatCount, sourceName } from '@/library/format'
import type { Category } from '@/library/view'
import { useLibraryStore } from '@/stores/library'
import { useRemovalStore } from '@/stores/removal'
import AppIcon from './AppIcon.vue'
import type { IconName } from './icons'
import ServerDialog from './ServerDialog.vue'
import SidebarItem from './SidebarItem.vue'

const TOOLS = [
  { screen: 'duplicates', title: 'Duplicates', icon: 'duplicates' },
  { screen: 'migration', title: 'Migration', icon: 'server' },
] as const

/** In the order of the Figma sidebar. Those without a kind are not built yet. */
const CATEGORY_ITEMS: { title: string; icon: IconName; kind?: Category }[] = [
  { title: 'Photos', icon: 'library', kind: 'photo' },
  { title: 'Videos', icon: 'play', kind: 'video' },
  { title: 'Sequel', icon: 'sequel' },
  { title: 'Series', icon: 'series' },
  { title: 'Music', icon: 'music', kind: 'audio' },
  { title: 'Audio Story', icon: 'audioStory' },
  { title: 'Story', icon: 'story' },
  { title: 'Documents', icon: 'documents' },
  { title: 'Unsorted', icon: 'unsorted' },
]

/** Groups that are designed but not built yet. */
const LATER = [
  { title: 'Tags', item: 'Your tags', icon: 'hash' },
  { title: 'Projects', item: 'Your projects', icon: 'folder' },
] as const

const library = useLibraryStore()
const removal = useRemovalStore()
const confirming = ref<number | null>(null)
const signingIn = ref<Login | null>(null)
/** In a small window these screens need the room, so only the icons stay. */
const narrow = computed(() => ['duplicates', 'connections'].includes(library.screen))

function status({ id, scanned, online }: Source) {
  if (!online) return { label: 'Offline', dot: 'bg-error' }
  if (library.scanning.includes(id)) {
    const active = library.scanning[0] === id ? 'Scanning' : 'Waiting'
    return { label: library.paused ? 'Paused' : active, dot: 'bg-warning' }
  }
  if (scanned) return { label: 'Synced', dot: 'bg-success' }
  return { label: 'Not scanned', dot: 'bg-error' }
}

function signedIn() {
  signingIn.value = null
  return library.refresh()
}

async function remove(id: number) {
  confirming.value = null
  await library.removeSource(id)
}
</script>

<template>
  <nav
    class="relative flex w-60 shrink-0 flex-col gap-4 overflow-y-auto border-r border-line p-3"
    :class="{ 'max-[1100px]:w-14 max-[1100px]:px-2': narrow }"
  >
    <div class="flex shrink-0 flex-col gap-0.5">
      <SidebarItem
        title="Connections"
        icon="network"
        :unready="!library.sources.length"
        :selected="library.screen === 'connections'"
        :narrow="narrow"
        @click="library.screen = 'connections'"
      />
      <SidebarItem
        title="Library"
        icon="library"
        :meta="formatCount(library.media.length)"
        :selected="library.screen === 'library' && !library.category"
        :narrow="narrow"
        @click="library.browse(null)"
      />
      <template v-if="library.sources.length">
        <SidebarItem
          v-for="tool in TOOLS"
          :key="tool.screen"
          :title="tool.title"
          :icon="tool.icon"
          :selected="library.screen === tool.screen"
          :narrow="narrow"
          @click="library.screen = tool.screen"
        >
          <template #meta>
            <span
              v-if="tool.screen === 'duplicates' && removal.view?.status === 'interrupted'"
              class="text-warning"
            >
              Interrupted
            </span>
          </template>
        </SidebarItem>
      </template>
    </div>

    <section class="flex shrink-0 flex-col gap-0.5" :class="{ 'max-[1100px]:hidden': narrow }">
      <h2 class="flex h-7 items-center px-2 text-xs font-medium text-muted">Categories</h2>
      <SidebarItem
        v-for="item in CATEGORY_ITEMS"
        :key="item.title"
        :title="item.title"
        :icon="item.icon"
        :unready="!item.kind"
        :meta="item.kind ? formatCount(library.totals[item.kind].count) : undefined"
        :selected="!!item.kind && library.screen === 'library' && library.category === item.kind"
        @click="item.kind && library.browse(item.kind)"
      />
    </section>

    <section
      v-for="group in LATER"
      :key="group.title"
      class="flex shrink-0 flex-col gap-0.5"
      :class="{ 'max-[1100px]:hidden': narrow }"
    >
      <h2 class="flex h-7 items-center px-2 text-xs font-medium text-muted">{{ group.title }}</h2>
      <SidebarItem :title="group.item" :icon="group.icon" unready />
    </section>

    <section class="flex shrink-0 flex-col gap-0.5" :class="{ 'max-[1100px]:hidden': narrow }">
      <header class="flex h-7 items-center justify-between px-2 text-xs font-medium text-muted">
        <h2 class="grow">Sources</h2>
        <button
          v-if="library.sources.length > library.offline.length"
          type="button"
          class="mr-1 cursor-pointer rounded p-0.5 hover:text-title"
          aria-label="Rescan all"
          title="Rescan all"
          @click="library.rescan(null)"
        >
          <AppIcon name="sync" class="size-3.5" />
        </button>
        <button
          type="button"
          class="cursor-pointer rounded p-0.5 hover:text-title"
          aria-label="Choose what to scan"
          title="Choose what to scan"
          @click="library.pickerOpen = true"
        >
          <AppIcon name="plus" class="size-3.5" />
        </button>
      </header>

      <ul class="flex flex-col gap-0.5">
        <li v-for="source in library.sources" :key="source.id" class="group">
          <div class="flex h-8 items-center gap-2 rounded-lg pr-3 pl-2" :title="source.path">
            <span class="size-1.5 shrink-0 rounded-full" :class="status(source).dot" />
            <span class="grow truncate font-medium">{{ sourceName(source) }}</span>
            <span class="shrink-0 text-xs text-muted group-focus-within:hidden group-hover:hidden">
              {{ status(source).label }}
            </span>
            <button
              v-if="source.signIn"
              type="button"
              class="shrink-0 cursor-pointer text-xs font-medium text-title"
              @click="signingIn = source.signIn"
            >
              Sign in
            </button>
            <button
              v-if="source.online && !library.scanning.includes(source.id)"
              type="button"
              class="sr-only shrink-0 cursor-pointer text-xs text-muted group-focus-within:not-sr-only group-hover:not-sr-only hover:text-title"
              @click="library.rescan(source.id)"
            >
              Rescan
            </button>
            <button
              type="button"
              class="sr-only shrink-0 cursor-pointer text-xs text-muted group-focus-within:not-sr-only group-hover:not-sr-only hover:text-title"
              @click="confirming = source.id"
            >
              Remove
            </button>
          </div>
          <div v-if="confirming === source.id" class="rounded-lg border border-line p-2 text-xs">
            <p class="mb-2 break-words text-muted">
              Remove “{{ sourceName(source) }}” from the library? Your files stay where they are.
            </p>
            <div class="flex gap-3">
              <button
                type="button"
                class="cursor-pointer font-medium text-title"
                @click="remove(source.id)"
              >
                Remove
              </button>
              <button type="button" class="cursor-pointer text-muted" @click="confirming = null">
                Cancel
              </button>
            </div>
          </div>
        </li>
      </ul>
    </section>

    <section class="flex shrink-0 flex-col gap-0.5" :class="{ 'max-[1100px]:hidden': narrow }">
      <h2 class="flex h-7 items-center px-2 text-xs font-medium text-muted">Devices</h2>
      <SidebarItem title="Nearby devices" icon="server" unready />
    </section>

    <ServerDialog v-if="signingIn" :login="signingIn" @close="signedIn" />
  </nav>
</template>
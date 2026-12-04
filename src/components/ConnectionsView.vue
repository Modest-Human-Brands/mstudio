<script setup lang="ts">
/** How each source is reached. */
import { computed, watch } from 'vue'
import { onKeyStroke, useIntervalFn } from '@vueuse/core'

import { sourceName } from '@/library/format'
import { useConnectionsStore } from '@/stores/connections'
import { useLibraryStore } from '@/stores/library'
import { useRemovalStore } from '@/stores/removal'
import ActionButton from './ActionButton.vue'
import ConnectionGraph from './ConnectionGraph.vue'
import SourcePanel from './SourcePanel.vue'
import TaskProgress from './TaskProgress.vue'

const library = useLibraryStore()
const store = useConnectionsStore()
const removal = useRemovalStore()

// Also after a scan or a drive coming and going.
watch(() => library.sources, store.refresh, { immediate: true })
// Keeps "Just now" true.
useIntervalFn(() => (store.now = Date.now()), 30_000, { immediateCallback: true })

const selected = computed(() => library.sources.find((source) => source.id === store.selected))
const online = computed(() => library.sources.filter((source) => source.online))
const all = computed(() => store.queue.length > 1)
const current = computed(() => library.sources.find((source) => source.id === store.testing))

onKeyStroke('Escape', () => {
  if (!library.pickerOpen) store.selected = null
})
</script>

<template>
  <div class="flex min-w-0">
    <main class="flex min-w-0 grow flex-col">
      <header class="flex h-14 shrink-0 items-center gap-3 px-6">
        <h1 class="grow truncate text-base font-medium text-title">Connections</h1>
        <template v-if="!selected">
          <div class="flex gap-1.5 max-[1100px]:hidden">
            <button
              type="button"
              aria-pressed="true"
              class="h-8 rounded-lg border border-accent bg-accent/25 px-3 font-medium text-title"
            >
              Compact
            </button>
            <button
              type="button"
              disabled
              class="h-8 rounded-lg border border-line px-3 font-medium whitespace-nowrap text-muted opacity-45"
            >
              Expanded · Not yet
            </button>
          </div>
          <ActionButton
            v-if="all"
            icon="close"
            kind="ghost"
            :disabled="store.cancelling"
            @click="store.cancel"
          >
            {{ store.cancelling ? 'Cancelling…' : 'Cancel test' }}
          </ActionButton>
          <ActionButton
            v-else
            icon="signal"
            kind="ghost"
            :disabled="
              !online.length || store.testing !== null || removal.view?.status === 'removing'
            "
            @click="store.test(online.map((source) => source.id))"
          >
            Test all
          </ActionButton>
          <ActionButton icon="plus" @click="library.pickerOpen = true">Add source</ActionButton>
        </template>
      </header>

      <TaskProgress
        v-if="all && current"
        class="shrink-0 px-6 pb-3"
        :label="`Testing ${sourceName(current)} · source ${store.at + 1} of ${store.queue.length}`"
        :fraction="store.overall.fraction"
        :detail="store.overall.left"
      />
      <div
        v-for="message in [store.error, library.notice].filter(Boolean)"
        :key="message!"
        role="alert"
        class="mx-6 mb-3 flex shrink-0 items-center gap-3 rounded-lg border border-error px-4 py-2"
      >
        <span class="min-w-0 grow break-words">{{ message }}</span>
        <button
          type="button"
          class="cursor-pointer text-muted"
          @click="message === store.error ? (store.error = null) : (library.notice = null)"
        >
          Dismiss
        </button>
      </div>

      <ConnectionGraph :sources="library.sources" class="min-h-0 grow" />
    </main>

    <SourcePanel v-if="selected" :source="selected" />
  </div>
</template>
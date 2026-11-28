<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue'
import { isTauri } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'

defineProps<{ title: string }>()

// There is no window to control when the interface runs in a plain browser.
const appWindow = isTauri() ? getCurrentWindow() : null
const maximized = ref(false)
let stopListening: (() => void) | undefined
let unmounted = false

async function readMaximized() {
  if (appWindow) maximized.value = await appWindow.isMaximized()
}

onMounted(async () => {
  if (!appWindow) return
  await readMaximized()
  // Also covers maximizing by double-click, keyboard shortcut or snapping.
  const stop = await appWindow.onResized(readMaximized)
  if (unmounted) stop()
  else stopListening = stop
})

onUnmounted(() => {
  unmounted = true
  stopListening?.()
})

const control = 'flex h-full w-11.5 cursor-default items-center justify-center text-body'
</script>

<template>
  <header
    data-tauri-drag-region="deep"
    class="flex h-11 shrink-0 items-center gap-2 border-b border-line pl-4"
  >
    <svg viewBox="0 0 20 20" class="size-5" aria-hidden="true">
      <rect width="20" height="20" rx="6" class="fill-accent" />
      <path
        d="M5.5 14V6.5L10 11.5L14.5 6.5V14"
        fill="none"
        stroke="white"
        stroke-width="1.8"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
    </svg>
    <span class="text-muted">/</span>
    <span class="truncate">{{ title }}</span>

    <div class="ml-auto flex h-full">
      <button
        type="button"
        :class="[control, 'hover:bg-field']"
        aria-label="Minimize"
        title="Minimize"
        @click="appWindow?.minimize()"
      >
        <svg viewBox="0 0 10 10" class="size-2.5" fill="none" stroke="currentColor">
          <path d="M0.5 5H9.5" stroke-width="1.2" stroke-linecap="round" />
        </svg>
      </button>
      <button
        type="button"
        :class="[control, 'hover:bg-field']"
        :aria-label="maximized ? 'Restore' : 'Maximize'"
        :title="maximized ? 'Restore' : 'Maximize'"
        @click="appWindow?.toggleMaximize()"
      >
        <svg viewBox="0 0 10 10" class="size-2.5" fill="none" stroke="currentColor">
          <path
            v-if="maximized"
            d="M0.6 2.8H7.2V9.4H0.6ZM2.8 2.8V0.6H9.4V7.2H7.2"
            stroke-width="1.2"
            stroke-linejoin="round"
          />
          <rect v-else x="0.6" y="0.6" width="8.8" height="8.8" rx="1" stroke-width="1.2" />
        </svg>
      </button>
      <button
        type="button"
        :class="[control, 'hover:bg-danger hover:text-title']"
        aria-label="Close"
        title="Close"
        @click="appWindow?.close()"
      >
        <svg viewBox="0 0 10 10" class="size-2.5" fill="none" stroke="currentColor">
          <path d="M1 1L9 9M9 1L1 9" stroke-width="1.2" stroke-linecap="round" />
        </svg>
      </button>
    </div>
  </header>
</template>
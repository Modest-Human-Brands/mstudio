<script setup lang="ts">
import { computed } from 'vue'
import { useClipboard } from '@vueuse/core'

import { useLibraryStore } from '@/stores/library'

const library = useLibraryStore()
const text = computed(() => library.scanReports.join('\n\n'))
const { copy, copied } = useClipboard({ legacy: true })
</script>

<template>
  <details class="shrink-0 rounded-lg border border-line px-4 py-2">
    <summary class="cursor-pointer font-medium text-title">Scan times</summary>
    <pre class="mt-2 max-h-52 overflow-auto font-sans text-xs whitespace-pre-wrap select-text">{{
      text
    }}</pre>
    <div class="mt-2 flex gap-4 text-xs">
      <button type="button" class="cursor-pointer font-medium text-title" @click="copy(text)">
        {{ copied ? 'Copied' : 'Copy' }}
      </button>
      <button type="button" class="cursor-pointer text-muted" @click="library.scanReports = []">
        Dismiss
      </button>
    </div>
  </details>
</template>
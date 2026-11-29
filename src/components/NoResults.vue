<script setup lang="ts">
/** The search and filter match nothing, as in the Figma "Library - No results" screen. */
import { computed } from 'vue'

import { TYPE_FILTERS } from '@/library/view'
import { useLibraryStore } from '@/stores/library'
import ActionButton from './ActionButton.vue'

const library = useLibraryStore()

const typed = computed(() => library.query.trim())
const type = computed(() =>
  TYPE_FILTERS.find((item) => item.value === library.typeFilter)!.label.toLowerCase(),
)
</script>

<template>
  <div class="flex flex-col items-center justify-center gap-2 p-4 text-center">
    <p class="max-w-full text-base font-medium break-words text-title">
      <template v-if="typed">No media matches “{{ typed }}”.</template>
      <template v-else>No {{ type }} in your library.</template>
    </p>
    <p class="text-muted">
      <template v-if="typed">Check the spelling, or clear the search and filter.</template>
      <template v-else>Clear the filter to see everything.</template>
    </p>
    <ActionButton icon="close" @click="library.clearFilters()">
      {{ typed ? 'Clear search and filter' : 'Clear filter' }}
    </ActionButton>
  </div>
</template>
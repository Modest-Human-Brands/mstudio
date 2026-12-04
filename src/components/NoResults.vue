<script setup lang="ts">
/** The search and filter match nothing, as in the Figma "Library - No results" screen. */
import { computed } from 'vue'

import { CATEGORIES, TYPE_FILTERS } from '@/library/view'
import { useLibraryStore } from '@/stores/library'
import ActionButton from './ActionButton.vue'

const library = useLibraryStore()

const typed = computed(() => library.query.trim())
const type = computed(() =>
  library.category
    ? CATEGORIES[library.category].items
    : TYPE_FILTERS.find((item) => item.value === library.typeFilter)!.label.toLowerCase(),
)
/** A category with nothing in it has no search or filter to clear. */
const empty = computed(() => !typed.value && !!library.category)

function leave() {
  if (empty.value) library.browse(null)
  else library.clearFilters()
}
</script>

<template>
  <div class="flex flex-col items-center justify-center gap-2 p-4 text-center">
    <p class="max-w-full text-base font-medium break-words text-title">
      <template v-if="typed">No media matches “{{ typed }}”.</template>
      <template v-else>No {{ type }} in your library.</template>
    </p>
    <p class="text-muted">
      <template v-if="empty">Your other media is in the library.</template>
      <template v-else-if="typed && library.category"
        >Check the spelling, or clear the search.</template
      >
      <template v-else-if="typed">Check the spelling, or clear the search and filter.</template>
      <template v-else>Clear the filter to see everything.</template>
    </p>
    <ActionButton :icon="empty ? 'library' : 'close'" @click="leave">
      <template v-if="empty">Show all media</template>
      <template v-else-if="typed">{{
        library.category ? 'Clear search' : 'Clear search and filter'
      }}</template>
      <template v-else>Clear filter</template>
    </ActionButton>
  </div>
</template>
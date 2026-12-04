<script setup lang="ts">
/** How large the grid's thumbnails are: left is small, right is large. */
import { SIZES } from '@/library/masonry'
import { useLibraryStore } from '@/stores/library'

const library = useLibraryStore()
const last = SIZES.length - 1
</script>

<template>
  <label class="flex items-center gap-3">
    <span class="max-[1100px]:sr-only">Thumbnail size</span>
    <input
      v-model.number="library.thumbSize"
      type="range"
      class="slider w-30"
      min="0"
      :max="last"
      step="1"
      :style="{ '--filled': `${(library.thumbSize / last) * 100}%` }"
    />
  </label>
</template>
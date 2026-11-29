<script setup lang="ts">
import { computed, useTemplateRef, watch } from 'vue'
import { useElementSize, useScroll } from '@vueuse/core'

import { layout, visible } from '@/library/masonry'
import { thumbnailKey } from '@/library/thumbnailQueue'
import { useLibraryStore } from '@/stores/library'
import MediaCard from './MediaCard.vue'

/** Extra space drawn above and below the screen. */
const OVERSCAN = 400

const library = useLibraryStore()
const viewport = useTemplateRef<HTMLElement>('viewport')
const { width, height } = useElementSize(viewport)
const { y } = useScroll(viewport)

const placed = computed(() => layout(library.shown, width.value))
// A new search, filter or sort starts at the top.
watch(
  () => [library.query, library.typeFilter, library.sortBy],
  () => {
    if (viewport.value) viewport.value.scrollTop = 0
  },
)
const shown = computed(() =>
  visible(placed.value, y.value - OVERSCAN, y.value + height.value + OVERSCAN).map((box) => ({
    box,
    media: library.shown[box.index]!,
  })),
)

watch(
  shown,
  (cards) => {
    // On-screen cards first, then the ones just outside.
    const onScreen = (top: number, size: number) =>
      top + size >= y.value && top <= y.value + height.value
    const ordered = [...cards].sort(
      (a, b) =>
        Number(onScreen(b.box.top, b.box.height)) - Number(onScreen(a.box.top, a.box.height)),
    )
    library.wantThumbnails(ordered.map((card) => card.media))
  },
  { immediate: true },
)
</script>

<template>
  <div ref="viewport" class="overflow-x-hidden overflow-y-scroll">
    <div class="relative" :style="{ height: `${placed.height}px` }">
      <MediaCard
        v-for="{ box, media } in shown"
        :key="media.id"
        :media="media"
        :thumb-height="box.thumbHeight"
        :thumbnail="library.thumbnails.get(thumbnailKey(media))"
        :offline="library.offlineIds.has(media.source)"
        @open="library.openViewer(media.id)"
        class="absolute"
        :style="{ left: `${box.left}px`, top: `${box.top}px`, width: `${box.width}px` }"
      />
    </div>
  </div>
</template>
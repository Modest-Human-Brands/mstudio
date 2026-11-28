<script setup lang="ts">
import { computed } from 'vue'

import type { Media } from '@/library/api'
import { formatBytes, ratioLabel, resolutionLabel } from '@/library/format'
import AppIcon from './AppIcon.vue'

const props = defineProps<{
  media: Media
  thumbHeight: number
  /** A URL, null when there is no thumbnail, or undefined while loading. */
  thumbnail: string | null | undefined
}>()

const label = computed(() => {
  if (props.media.cloud) return 'Online only'
  const extension = props.media.name.split('.').at(-1)?.toUpperCase()
  return props.media.kind === 'video' ? `Video · ${extension}` : extension
})
</script>

<template>
  <figure class="flex flex-col gap-1" :title="media.name">
    <div
      class="flex items-center justify-center overflow-hidden rounded-lg border border-line bg-raised"
      :style="{ height: `${thumbHeight}px` }"
    >
      <img
        v-if="thumbnail"
        :src="thumbnail"
        alt=""
        class="size-full object-cover"
        draggable="false"
      />
      <span v-else-if="thumbnail === null" class="text-xs text-muted">{{ label }}</span>
    </div>
    <figcaption class="flex flex-col text-xs">
      <span class="truncate font-medium text-title">{{ media.name }}</span>
      <span class="mt-1 flex h-4 items-center gap-1.5 overflow-hidden whitespace-nowrap text-muted">
        <template v-if="media.width && media.height">
          <AppIcon name="resolution" class="size-3 shrink-0" />
          <span>{{ resolutionLabel(media.width, media.height) }}</span>
          <AppIcon name="ratio" class="size-3 shrink-0" />
          <span>{{ ratioLabel(media.width, media.height) }}</span>
        </template>
        <span>{{ formatBytes(media.size) }}</span>
      </span>
    </figcaption>
  </figure>
</template>
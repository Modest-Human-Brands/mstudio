<script setup lang="ts">
import { computed } from 'vue'

import type { Media } from '@/library/api'
import {
  formatBytes,
  formatCount,
  formatDuration,
  ratioLabel,
  resolutionLabel,
} from '@/library/format'
import AppIcon from './AppIcon.vue'

const props = defineProps<{
  media: Media
  thumbHeight: number
  /** A URL, null when there is no thumbnail, or undefined while loading. */
  thumbnail: string | null | undefined
  /** Its drive is disconnected. */
  offline?: boolean
}>()

const emit = defineEmits<{ open: [] }>()

const playable = computed(() => props.media.kind !== 'photo')
const open = () => playable.value && emit('open')

/** The two best qualities, so the badge fits the narrowest card. */
const badge = computed(() => {
  const { kind, incomplete, qualities } = props.media
  if (kind !== 'stream') return null
  if (incomplete) return 'Incomplete stream'
  const rest = qualities.length > 2 ? ` +${qualities.length - 2}` : ''
  return qualities.length ? qualities.slice(0, 2).join(' · ') + rest : 'Stream'
})

const tooltip = computed(() => {
  const { name, qualities, files, kind } = props.media
  if (kind !== 'stream') return name
  const what = `${formatCount(files)} ${files === 1 ? 'file' : 'files'}`
  return [name, qualities.join(', '), what].filter(Boolean).join('\n')
})

const label = computed(() => {
  if (props.media.cloud) return 'Online only'
  if (props.media.kind === 'stream') return 'Stream'
  const extension = props.media.name.split('.').at(-1)?.toUpperCase()
  return props.media.kind === 'video' ? `Video · ${extension}` : extension
})
</script>

<template>
  <figure
    class="group flex flex-col gap-1"
    :class="{ 'cursor-pointer outline-none': playable }"
    :title="tooltip"
    :role="playable ? 'button' : undefined"
    :tabindex="playable ? 0 : undefined"
    :aria-label="playable ? `Open ${media.name}` : undefined"
    @click="open"
    @keydown.enter.prevent="open"
    @keydown.space.prevent="open"
  >
    <div
      class="relative flex items-center justify-center overflow-hidden rounded-lg border border-line bg-raised"
      :class="{ 'group-hover:border-accent group-focus-visible:border-accent': playable }"
      :style="{ height: `${thumbHeight}px` }"
    >
      <div v-if="media.kind === 'audio'" class="flex flex-col items-center gap-2 text-muted">
        <AppIcon name="audio" class="size-8" :class="{ 'opacity-40': offline }" />
        <span class="text-xs">{{ label }}</span>
      </div>
      <img
        v-else-if="thumbnail"
        :src="thumbnail"
        alt=""
        class="size-full object-cover"
        :class="{ 'opacity-40': offline }"
        draggable="false"
      />
      <span v-else-if="thumbnail === null" class="text-xs text-muted">{{ label }}</span>
      <span
        v-if="badge"
        class="absolute top-2 left-2 flex h-5 max-w-[calc(100%-1rem)] items-center gap-1 rounded-sm px-1.5 text-xs font-medium"
        :class="media.incomplete ? 'bg-canvas/85 text-warning' : 'bg-raised/72 text-title'"
      >
        <AppIcon name="video" class="size-3 shrink-0" />
        <span class="truncate">{{ badge }}</span>
      </span>
      <span
        v-if="offline"
        class="absolute bottom-2 left-2 rounded-md bg-canvas/85 px-2 py-0.5 text-xs text-title"
      >
        Offline
      </span>
      <span
        v-if="media.duration"
        class="absolute right-2 bottom-2 flex h-5 items-center gap-1 rounded-sm bg-raised/72 px-1.5 font-mono text-xs font-medium tracking-wider text-title"
      >
        <AppIcon name="play" class="size-2.5" />
        {{ formatDuration(media.duration) }}
      </span>
    </div>
    <figcaption class="flex flex-col text-xs">
      <span class="truncate font-medium text-title">{{ media.name }}</span>
      <span class="mt-1 flex h-4 items-center gap-1.5 overflow-hidden whitespace-nowrap text-muted">
        <template v-if="media.kind !== 'stream' && media.width && media.height">
          <AppIcon name="resolution" class="size-3 shrink-0" />
          <span>{{ resolutionLabel(media.width, media.height) }}</span>
          <AppIcon name="ratio" class="size-3 shrink-0" />
          <span>{{ ratioLabel(media.width, media.height) }}</span>
        </template>
        <span>{{ formatBytes(media.size) }}</span>
        <span v-if="media.kind === 'stream'" class="truncate">
          · {{ formatCount(media.files) }} {{ media.files === 1 ? 'file' : 'files' }}
        </span>
      </span>
    </figcaption>
  </figure>
</template>